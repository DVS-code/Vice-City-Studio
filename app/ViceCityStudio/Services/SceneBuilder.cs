using System.Numerics;
using System.Text.Json.Nodes;
using HelixToolkit.SharpDX.Core;
using HelixToolkit.WinUI;
using SDX = SharpDX;

namespace GTA6TechStudio.Services;

/// <summary>One drawable primitive of a loaded model, ready for the viewport.</summary>
public sealed class ViewMesh
{
    public string Name { get; init; } = "";
    /// <summary>The glTF mesh it is a primitive of: a vehicle's piece.</summary>
    public string Piece { get; init; } = "";
    /// <summary>That mesh's number in the file, and the primitive's in it.</summary>
    public int Mesh { get; init; }
    public int Primitive { get; init; }
    public string MaterialName { get; init; } = "";
    public MeshGeometry3D Geometry { get; init; } = null!;
    public int MaterialIndex { get; init; }
    public bool Transparent { get; init; }
    /// <summary>The number of the surface each point of a vehicle's body has (<see cref="CarSurface"/>), where part-scene tells it.</summary>
    public byte[]? Surfaces { get; init; }
    /// <summary>It has a colour a point, which its material is multiplied with.</summary>
    public bool Coloured => Geometry.Colors?.Count > 0;
    public int Vertices => Geometry.Positions?.Count ?? 0;
    public int Triangles => (Geometry.TriangleIndices?.Count ?? 0) / 3;
}

/// <summary>A material as the viewport draws it: base colour (factor and texture) and alpha.</summary>
public sealed class ViewMaterial
{
    public string Name { get; init; } = "";
    public SDX.Color4 BaseColor { get; init; } = new(0.8f, 0.8f, 0.8f, 1f);
    /// <summary>The colour as glTF has it: linear, and multiplied with the texture.</summary>
    public SDX.Color4 Factor { get; init; } = new(1f, 1f, 1f, 1f);
    public byte[]? BaseColorImage { get; init; }
    public byte[]? NormalImage { get; init; }
    /// <summary>glTF's roughness (green) and metal (blue) picture, and the two numbers it is multiplied with.</summary>
    public byte[]? RoughImage { get; init; }
    public float Roughness { get; init; } = 1;
    public float Metal { get; init; } = 1;
    public bool DoubleSided { get; init; }
    /// <summary>The backend says so of a person's face and body.</summary>
    public bool Skin { get; init; }
    /// <summary>And of a metal whose picture has the shade of its links only.</summary>
    public bool Silver { get; init; }
    public string AlphaMode { get; init; } = "OPAQUE";
}

/// <summary>A bone of the model's skeleton at rest, for the bone overlay and the converter.</summary>
public sealed record ViewBone(int Node, string Name, int Parent, Vector3 Position);

public sealed class ViewScene
{
    public List<ViewMesh> Meshes { get; } = new();
    public List<ViewMaterial> Materials { get; } = new();
    public List<ViewBone> Bones { get; } = new();
    public SDX.BoundingBox Bounds { get; set; }
    public string SourcePath { get; init; } = "";
    public int TotalVertices => Meshes.Sum(m => m.Vertices);
    public int TotalTriangles => Meshes.Sum(m => m.Triangles);
}

public static class SceneBuilder
{
    /// <summary>Reads every triangle primitive of the default scene. Runs off the UI thread.</summary>
    public static ViewScene Build(GltfDocument doc)
    {
        var scene = new ViewScene { SourcePath = doc.SourcePath };
        var world = doc.WorldMatrices();
        var parents = doc.Parents();

        foreach (var material in doc.Array("materials"))
            scene.Materials.Add(ReadMaterial(doc, material!.AsObject()));
        if (scene.Materials.Count == 0) scene.Materials.Add(new ViewMaterial { Name = "default" });

        // Nodes of the scene (or every node when no scene is given).
        var sceneNodes = new List<int>();
        var scenes = doc.Array("scenes");
        int sceneIndex = doc.Json["scene"]?.GetValue<int>() ?? 0;
        if (scenes.Count > sceneIndex && scenes[sceneIndex]?["nodes"] is JsonArray roots)
        {
            var stack = new Stack<int>(roots.Select(r => r!.GetValue<int>()));
            while (stack.Count > 0)
            {
                int n = stack.Pop();
                sceneNodes.Add(n);
                if (doc.Array("nodes")[n]?["children"] is JsonArray children)
                    foreach (var c in children) stack.Push(c!.GetValue<int>());
            }
        }
        else
        {
            sceneNodes.AddRange(Enumerable.Range(0, doc.Array("nodes").Count));
        }

        var min = new Vector3(float.MaxValue);
        var max = new Vector3(float.MinValue);

        foreach (int nodeIndex in sceneNodes)
        {
            var node = doc.Array("nodes")[nodeIndex]!.AsObject();
            if (node["mesh"] is not JsonNode meshRef) continue;
            var mesh = doc.Array("meshes")[meshRef.GetValue<int>()]!.AsObject();
            // A skinned mesh is drawn as its skeleton's rest pose places it (joint world × inverse bind, blended by weight).
            bool skinned = node["skin"] != null;
            Matrix4x4[]? skinMatrices = skinned ? SkinMatrices(doc, node["skin"]!.GetValue<int>(), world) : null;
            var transform = skinned ? Matrix4x4.Identity : world[nodeIndex];
            Matrix4x4.Invert(transform, out var inverse);
            var normalMatrix = Matrix4x4.Transpose(inverse);
            string meshName = mesh["name"]?.GetValue<string>() ?? node["name"]?.GetValue<string>() ?? $"mesh_{meshRef}";

            if (mesh["primitives"] is not JsonArray primitives) continue;
            int p = 0;
            foreach (var primNode in primitives)
            {
                var prim = primNode!.AsObject();
                int mode = prim["mode"]?.GetValue<int>() ?? 4;
                if (mode != 4) { p++; continue; } // triangles only
                var attributes = prim["attributes"]!.AsObject();
                if (attributes["POSITION"] is not JsonNode posRef) { p++; continue; }

                var positions = doc.ReadFloats(posRef.GetValue<int>(), out _);
                int vertexCount = positions.Length / 3, colourWidth = 4;
                float[]? normals = attributes["NORMAL"] is JsonNode nRef ? doc.ReadFloats(nRef.GetValue<int>(), out _) : null;
                float[]? colours = attributes["COLOR_0"] is JsonNode cRef ? doc.ReadFloats(cRef.GetValue<int>(), out colourWidth) : null;
                float[]? uvs = attributes["TEXCOORD_0"] is JsonNode uRef ? doc.ReadFloats(uRef.GetValue<int>(), out _) : null;
                int[] indices = prim["indices"] is JsonNode iRef ? doc.ReadIndices(iRef.GetValue<int>()) : Enumerable.Range(0, vertexCount).ToArray();
                if (skinMatrices != null && attributes["JOINTS_0"] is JsonNode jRef && attributes["WEIGHTS_0"] is JsonNode wRef)
                {
                    var js = doc.ReadInts(jRef.GetValue<int>());
                    var ws = doc.ReadFloats(wRef.GetValue<int>(), out _);
                    ApplySkin(positions, normals, js, ws, skinMatrices);
                }

                var posCol = new Vector3Collection(vertexCount);
                var normCol = normals != null ? new Vector3Collection(vertexCount) : null;
                var uvCol = uvs != null ? new Vector2Collection(vertexCount) : null;
                for (int v = 0; v < vertexCount; v++)
                {
                    var pos = Vector3.Transform(new Vector3(positions[v * 3], positions[v * 3 + 1], positions[v * 3 + 2]), transform);
                    if (!float.IsFinite(pos.X) || !float.IsFinite(pos.Y) || !float.IsFinite(pos.Z)) pos = Vector3.Zero;
                    posCol.Add(new SDX.Vector3(pos.X, pos.Y, pos.Z));
                    min = Vector3.Min(min, pos);
                    max = Vector3.Max(max, pos);
                    if (normCol != null)
                    {
                        var n = Vector3.Normalize(Vector3.TransformNormal(new Vector3(normals![v * 3], normals[v * 3 + 1], normals[v * 3 + 2]), normalMatrix));
                        if (!float.IsFinite(n.X)) n = Vector3.UnitY;
                        normCol.Add(new SDX.Vector3(n.X, n.Y, n.Z));
                    }
                    uvCol?.Add(new SDX.Vector2(uvs![v * 2], uvs[v * 2 + 1]));
                }

                var idxCol = new IntCollection(indices.Length);
                for (int i = 0; i + 2 < indices.Length; i += 3)
                {
                    int a = indices[i], b = indices[i + 1], c = indices[i + 2];
                    if (a >= vertexCount || b >= vertexCount || c >= vertexCount) continue;
                    idxCol.Add(a); idxCol.Add(b); idxCol.Add(c);
                }

                int materialIndex = prim["material"]?.GetValue<int>() ?? 0;
                if (materialIndex >= scene.Materials.Count) materialIndex = 0;
                var material = scene.Materials[materialIndex];

                var geometry = new MeshGeometry3D { Positions = posCol, TriangleIndices = idxCol, TextureCoordinates = uvCol };
                if (normCol != null) geometry.Normals = normCol;
                else geometry.Normals = geometry.CalculateNormals();
                // Normal maps need tangents; without them Helix shades the surface almost black.
                if (uvCol != null && uvCol.Count == posCol.Count)
                    ComputeTangents(geometry);
                if (colours != null && colours.Length >= vertexCount * colourWidth)
                {
                    // the viewport puts these in place of the material's colour, so that goes in here
                    var by = material.Factor;
                    // a see-through material's points say how see-through they are: a hairline fades out so
                    bool fades = material.AlphaMode == "BLEND" && colourWidth >= 4;
                    var colourCol = new Color4Collection(vertexCount);
                    for (int v = 0; v < vertexCount; v++)
                    {
                        int at = v * colourWidth;
                        colourCol.Add(new SDX.Color4(LinearToScreen(colours[at] * by.Red), LinearToScreen(colours[at + 1] * by.Green), LinearToScreen(colours[at + 2] * by.Blue),
                            fades ? colours[at + 3] * by.Alpha : by.Alpha));
                    }
                    geometry.Colors = colourCol;
                }
                geometry.UpdateBounds();

                scene.Meshes.Add(new ViewMesh
                {
                    Name = primitives.Count > 1 ? $"{meshName} [{p}]" : meshName,
                    Piece = meshName,
                    Mesh = meshRef.GetValue<int>(),
                    Primitive = p,
                    MaterialName = material.Name,
                    MaterialIndex = materialIndex,
                    Geometry = geometry,
                    Surfaces = prim["extras"] is JsonObject told && told["surfaces"] is JsonValue sRef ? System.Array.ConvertAll(doc.ReadInts(sRef.GetValue<int>()), v => (byte)v) : null,
                    Transparent = material.AlphaMode == "BLEND"
                });
                p++;
            }
        }

        // Skeleton: every joint of every skin, at rest.
        var joints = new HashSet<int>();
        foreach (var skin in doc.Array("skins"))
            if (skin?["joints"] is JsonArray js)
                foreach (var j in js) joints.Add(j!.GetValue<int>());
        foreach (int j in joints.OrderBy(j => j))
        {
            var t = world[j].Translation;
            int parent = parents[j];
            while (parent >= 0 && !joints.Contains(parent)) parent = parents[parent];
            scene.Bones.Add(new ViewBone(j, doc.NodeName(j), parent, t));
        }

        if (min.X > max.X) { min = Vector3.Zero; max = Vector3.One; }
        scene.Bounds = new SDX.BoundingBox(new SDX.Vector3(min.X, min.Y, min.Z), new SDX.Vector3(max.X, max.Y, max.Z));
        Render.Known.Keep(scene);
        return scene;
    }

    /// <summary>Per joint of skin <paramref name="skinIndex"/>: inverse bind × joint world, the rest pose's skinning matrix.</summary>
    private static Matrix4x4[]? SkinMatrices(GltfDocument doc, int skinIndex, Matrix4x4[] world)
    {
        if (doc.Array("skins")[skinIndex] is not JsonObject skin || skin["joints"] is not JsonArray joints) return null;
        float[]? ibm = skin["inverseBindMatrices"] is JsonNode r ? doc.ReadFloats(r.GetValue<int>(), out _) : null;
        var result = new Matrix4x4[joints.Count];
        for (int k = 0; k < joints.Count; k++)
        {
            var inverse = Matrix4x4.Identity;
            if (ibm != null && ibm.Length >= (k + 1) * 16)
            {
                var f = ibm.AsSpan(k * 16, 16);
                inverse = new Matrix4x4(f[0], f[1], f[2], f[3], f[4], f[5], f[6], f[7], f[8], f[9], f[10], f[11], f[12], f[13], f[14], f[15]);
            }
            result[k] = inverse * world[joints[k]!.GetValue<int>()];
        }
        return result;
    }

    private static void ApplySkin(float[] positions, float[]? normals, int[] joints, float[] weights, Matrix4x4[] skin)
    {
        int count = positions.Length / 3;
        for (int v = 0; v < count && v * 4 + 3 < joints.Length; v++)
        {
            var p = new Vector3(positions[v * 3], positions[v * 3 + 1], positions[v * 3 + 2]);
            var n = normals != null ? new Vector3(normals[v * 3], normals[v * 3 + 1], normals[v * 3 + 2]) : Vector3.Zero;
            Vector3 sp = Vector3.Zero, sn = Vector3.Zero;
            float total = 0;
            for (int k = 0; k < 4; k++)
            {
                float w = weights[v * 4 + k];
                int j = joints[v * 4 + k];
                if (w <= 0 || j < 0 || j >= skin.Length) continue;
                sp += Vector3.Transform(p, skin[j]) * w;
                sn += Vector3.TransformNormal(n, skin[j]) * w;
                total += w;
            }
            if (total <= 0) continue;
            sp /= total;
            positions[v * 3] = sp.X; positions[v * 3 + 1] = sp.Y; positions[v * 3 + 2] = sp.Z;
            if (normals != null)
            {
                normals[v * 3] = sn.X; normals[v * 3 + 1] = sn.Y; normals[v * 3 + 2] = sn.Z;
            }
        }
    }

    /// <summary>glTF's colour factors are linear; the viewport draws colours as they go to the screen (sRGB).</summary>
    public static float LinearToScreen(float v) => v <= 0.0031308f ? 12.92f * v : 1.055f * MathF.Pow(v, 1 / 2.4f) - 0.055f;

    private static ViewMaterial ReadMaterial(GltfDocument doc, JsonObject m)
    {
        var pbr = m["pbrMetallicRoughness"] as JsonObject;
        var factor = pbr?["baseColorFactor"] is JsonArray f && f.Count == 4
            ? new SDX.Color4(f[0]!.GetValue<float>(), f[1]!.GetValue<float>(), f[2]!.GetValue<float>(), f[3]!.GetValue<float>())
            : new SDX.Color4(1f, 1f, 1f, 1f);
        byte[]? baseImage = null;
        if (pbr?["baseColorTexture"]?["index"] is JsonNode bt && doc.TextureImage(bt.GetValue<int>()) is int bi)
            baseImage = doc.ImageBytes(bi);
        var alpha = m["alphaMode"]?.GetValue<string>() ?? "OPAQUE";
        if (baseImage != null && alpha == "OPAQUE") baseImage = Pictures.Solid(baseImage);
        byte[]? normalImage = null;
        if (m["normalTexture"]?["index"] is JsonNode nt && doc.TextureImage(nt.GetValue<int>()) is int ni)
            normalImage = doc.ImageBytes(ni);
        byte[]? roughImage = null;
        if (pbr?["metallicRoughnessTexture"]?["index"] is JsonNode rt && doc.TextureImage(rt.GetValue<int>()) is int ri)
            roughImage = doc.ImageBytes(ri);
        return new ViewMaterial
        {
            RoughImage = roughImage,
            Roughness = pbr?["roughnessFactor"]?.GetValue<float>() ?? 1,
            Metal = pbr?["metallicFactor"]?.GetValue<float>() ?? 1,
            Name = m["name"]?.GetValue<string>() ?? "material",
            BaseColor = baseImage != null ? factor
                : factor == new SDX.Color4(1f, 1f, 1f, 1f) ? new SDX.Color4(0.8f, 0.8f, 0.8f, 1f)
                : new SDX.Color4(LinearToScreen(factor.Red), LinearToScreen(factor.Green), LinearToScreen(factor.Blue), factor.Alpha),
            Factor = factor,
            BaseColorImage = baseImage,
            NormalImage = normalImage,
            DoubleSided = m["doubleSided"]?.GetValue<bool>() ?? false,
            Skin = (m["extras"] as JsonObject)?["skin"]?.GetValue<bool>() ?? false,
            Silver = (m["extras"] as JsonObject)?["silver"]?.GetValue<bool>() ?? false,
            AlphaMode = alpha
        };
    }

    /// <summary>Per-vertex tangents and bitangents from positions, normals and UVs (Lengyel's method).</summary>
    private static void ComputeTangents(MeshGeometry3D g)
    {
        var pos = g.Positions; var nrm = g.Normals; var uv = g.TextureCoordinates; var idx = g.TriangleIndices;
        int n = pos.Count;
        var tan = new SDX.Vector3[n];
        var bit = new SDX.Vector3[n];
        for (int i = 0; i + 2 < idx.Count; i += 3)
        {
            int a = idx[i], b = idx[i + 1], c = idx[i + 2];
            var e1 = pos[b] - pos[a]; var e2 = pos[c] - pos[a];
            var d1 = uv[b] - uv[a]; var d2 = uv[c] - uv[a];
            float det = d1.X * d2.Y - d2.X * d1.Y;
            if (Math.Abs(det) < 1e-12f) continue;
            float r = 1f / det;
            var t = (e1 * d2.Y - e2 * d1.Y) * r;
            var bt = (e2 * d1.X - e1 * d2.X) * r;
            tan[a] += t; tan[b] += t; tan[c] += t;
            bit[a] += bt; bit[b] += bt; bit[c] += bt;
        }
        var tangents = new Vector3Collection(n);
        var bitangents = new Vector3Collection(n);
        for (int v = 0; v < n; v++)
        {
            var normal = nrm[v];
            // Gram-Schmidt against the normal; fall back to any perpendicular axis.
            var t = tan[v] - normal * SDX.Vector3.Dot(normal, tan[v]);
            if (t.LengthSquared() < 1e-12f)
                t = SDX.Vector3.Cross(normal, Math.Abs(normal.Y) < 0.9f ? SDX.Vector3.UnitY : SDX.Vector3.UnitX);
            t.Normalize();
            var bt = SDX.Vector3.Cross(normal, t);
            if (SDX.Vector3.Dot(bt, bit[v]) < 0) bt = -bt;
            tangents.Add(t);
            bitangents.Add(bt);
        }
        g.Tangents = tangents;
        g.BiTangents = bitangents;
    }

    /// <summary>
    /// A Phong material for the viewport (created on the UI thread). <paramref name="reused"/>: it may leave the scene and
    /// come back, so its pictures stay open. <paramref name="coloured"/>: for a mesh with a colour a point.
    /// </summary>
    public static PhongMaterial CreateMaterial(ViewMaterial m, bool textured, bool reused = false, bool coloured = false)
    {
        var material = new PhongMaterial
        {
            DiffuseColor = m.BaseColor,
            AmbientColor = new SDX.Color4(0.25f, 0.25f, 0.25f, 1f),
            SpecularColor = new SDX.Color4(0.15f, 0.15f, 0.15f, 1f),
            SpecularShininess = 30f,
            VertexColorBlendingFactor = coloured ? 1 : 0
        };
        if (textured && m.BaseColorImage != null)
        {
            material.DiffuseMap = new TextureModel(new MemoryStream(m.BaseColorImage), autoCloseStream: !reused);
            material.DiffuseColor = new SDX.Color4(LinearToScreen(m.Factor.Red), LinearToScreen(m.Factor.Green), LinearToScreen(m.Factor.Blue), m.Factor.Alpha);
        }
        if (textured && m.NormalImage != null)
            material.NormalMap = new TextureModel(new MemoryStream(m.NormalImage), autoCloseStream: !reused);
        return material;
    }
}
