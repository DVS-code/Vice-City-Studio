using System.Numerics;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;

namespace GTA6TechStudio.Services;

/// <summary>How one source joint ends up on the GTA VI skeleton.</summary>
public sealed record BoneMapping(string Source, string Target, string Rule);

public sealed class ConversionResult
{
    public string OutputGlb { get; init; } = "";
    public string BoneMapFile { get; init; } = "";
    public string TemplateFile { get; init; } = "";
    public string ReportFile { get; init; } = "";
    public List<BoneMapping> Mappings { get; init; } = new();
    public List<string> Warnings { get; init; } = new();
    public float Scale { get; init; }
    public int Vertices { get; init; }
    public int Triangles { get; init; }
}

/// <summary>
/// Re-rigs a humanoid glTF onto the GTA VI ped skeleton (SKEL_* bone names): the joint naming of Mixamo, Unreal /
/// MetaHuman, VRM, Sketchfab and the Khronos samples is recognised (after the FH6 Character Converter's
/// humanoid_import), joints the skeleton has no place for hand their weights to their nearest mapped ancestor, and the
/// model is scaled to the target character's height. The result is a GLB on GTA VI bone names, the form a drawable
/// writer needs.
/// </summary>
public static class CharacterConverter
{
    // ---------- naming ----------

    /// <summary>The Unreal-style canonical name of a humanoid joint (pelvis, spine_01, upperarm_l, index_01_r…), or the name itself.</summary>
    public static string Canonical(string name)
    {
        var direct = CanonicalCore(name);
        if (direct != name) return direct;
        // Sketchfab and some exporters append a node number (mixamorig_Hips_01, mixamorig_LeftForeArm_010): try without it.
        var stripped = Regex.Replace(name, @"_\d+$", "");
        if (stripped != name)
        {
            var again = CanonicalCore(stripped);
            if (again != stripped) return again;
        }
        return name;
    }

    private static string CanonicalCore(string name)
    {
        var raw = Regex.Replace(name, @"_\d+$", "");
        if (Regex.IsMatch(name, @"^(?:.*:)?(?:Hips|Spine\d*|Neck\d*|Head|Left\w+|Right\w+)_\d+$")) name = raw;
        if (raw is "root" or "pelvis" or "head" ||
            Regex.IsMatch(raw, @"^(spine|neck)_\d\d$|^(clavicle|upperarm|lowerarm|hand|thigh|calf|foot|ball)_[lr]$|^(thumb|index|middle|ring|pinky)_(\d\d|metacarpal)_[lr]$"))
            return raw;

        var key = Regex.Replace(name.Split(':').Last().ToLowerInvariant(), "[^a-z0-9]", "");
        if (key.StartsWith("mixamorig")) key = key["mixamorig".Length..];
        // Blender's Rigify / DEF- prefixes and "bip01" style rigs.
        foreach (var prefix in new[] { "def", "bip01", "bip001", "armature", "jnt", "bn" })
            if (key.StartsWith(prefix) && key.Length > prefix.Length + 2) key = key[prefix.Length..];

        var center = new Dictionary<string, string>
        {
            ["hips"] = "pelvis", ["hip"] = "pelvis", ["pelvis"] = "pelvis", ["spine"] = "spine_01", ["spine1"] = "spine_03",
            ["spine2"] = "spine_05", ["spine3"] = "spine_05", ["chest"] = "spine_03", ["upperchest"] = "spine_05",
            ["neck"] = "neck_01", ["neck1"] = "neck_02", ["head"] = "head", ["root"] = "root", ["rootjoint"] = "root"
        };
        if (center.TryGetValue(key, out var c)) return c;

        var sample = key.StartsWith("skeleton") ? key["skeleton".Length..] : key;
        var centers = new Dictionary<string, string>
        {
            ["torsojoint1"] = "pelvis", ["torsojoint2"] = "spine_03", ["torsojoint3"] = "spine_05", ["neckjoint1"] = "neck_01", ["neckjoint2"] = "head"
        };
        if (centers.TryGetValue(sample, out var sc)) return sc;

        foreach (var (side, longSide) in new[] { ("l", "left"), ("r", "right") })
        {
            foreach (var (n, bone) in new[] { ("1", "thigh"), ("2", "calf"), ("3", "foot"), ("5", "ball") })
                if (sample == $"legjoint{side}{n}") return $"{bone}_{side}";
            foreach (var (n, bone) in new[] { ("1", "upperarm"), ("2", "lowerarm"), ("3", "hand") })
                if (sample == $"armjoint{side}{n}") return $"{bone}_{side}";

            var aliases = new (string Suffix, string Target)[]
            {
                ("shoulder", "clavicle"), ("clavicle", "clavicle"), ("upperarm", "upperarm"), ("arm", "upperarm"),
                ("forearm", "lowerarm"), ("lowerarm", "lowerarm"), ("hand", "hand"), ("wrist", "hand"),
                ("upleg", "thigh"), ("upperleg", "thigh"), ("thigh", "thigh"), ("leg", "calf"), ("lowerleg", "calf"),
                ("shin", "calf"), ("knee", "calf"), ("calf", "calf"), ("foot", "foot"), ("ankle", "foot"),
                ("toebase", "ball"), ("toe", "ball"), ("toes", "ball"), ("ball", "ball")
            };
            foreach (var (suffix, target) in aliases)
                if (key == longSide + suffix || key == suffix + longSide || key == side + suffix || key == suffix + side ||
                    key == suffix + "_" + side)
                    return $"{target}_{side}";

            foreach (var (finger, canon) in new[] { ("thumb", "thumb"), ("index", "index"), ("middle", "middle"), ("ring", "ring"), ("pinky", "pinky"), ("little", "pinky") })
            {
                for (int i = 1; i <= 4; i++)
                {
                    if (key == $"{longSide}hand{finger}{i}" || key == $"{longSide}{finger}{i}" || key == $"{finger}{i}{side}" ||
                        key == $"{finger}{i}{longSide}" || key == $"{side}{finger}{i}")
                        return i == 4 ? $"{canon}_end_{side}" : $"{canon}_{i:00}_{side}";
                }
            }
        }
        return name;
    }

    /// <summary>The GTA VI ped bone for a canonical name, or null.</summary>
    public static string? Gta6Bone(string canonical)
    {
        switch (canonical)
        {
            case "root": return "SKEL_ROOT";
            case "pelvis": return "SKEL_Pelvis";
            case "spine_01": return "SKEL_Spine1";
            case "spine_02": return "SKEL_Spine2";
            case "spine_03": return "SKEL_Spine3";
            case "spine_04": return "SKEL_Spine4";
            case "spine_05": return "SKEL_Spine5";
            case "neck_01": return "SKEL_Neck0";
            case "neck_02": return "SKEL_Neck1";
            case "head": return "SKEL_Head";
        }
        var m = Regex.Match(canonical, @"^(clavicle|upperarm|lowerarm|hand|thigh|calf|foot|ball)_([lr])$");
        if (m.Success)
        {
            var side = m.Groups[2].Value == "l" ? "L" : "R";
            return m.Groups[1].Value switch
            {
                "clavicle" => $"SKEL_{side}_Clavicle",
                "upperarm" => $"SKEL_{side}_UpperArm",
                "lowerarm" => $"SKEL_{side}_Forearm",
                "hand" => $"SKEL_{side}_Hand",
                "thigh" => $"SKEL_{side}_Thigh",
                "calf" => $"SKEL_{side}_Calf",
                "foot" => $"SKEL_{side}_Foot",
                "ball" => $"SKEL_{side}_Toe0",
                _ => null
            };
        }
        // Fingers: thumb 0 (three joints), index 1, middle 2, ring 3, pinky 4 (metacarpal then three joints).
        m = Regex.Match(canonical, @"^(thumb|index|middle|ring|pinky)_(metacarpal|\d\d)_([lr])$");
        if (m.Success)
        {
            var side = m.Groups[3].Value == "l" ? "L" : "R";
            int finger = Array.IndexOf(new[] { "thumb", "index", "middle", "ring", "pinky" }, m.Groups[1].Value);
            var part = m.Groups[2].Value;
            int joint;
            if (finger == 0) joint = part == "metacarpal" ? 0 : Math.Min(int.Parse(part) - 1, 2);
            else joint = part == "metacarpal" ? 0 : Math.Min(int.Parse(part), 3);
            return $"SKEL_{side}_Finger{finger}{joint}";
        }
        return null;
    }

    private static readonly string[] Required =
    {
        "SKEL_Pelvis", "SKEL_Head", "SKEL_L_UpperArm", "SKEL_L_Forearm", "SKEL_L_Hand", "SKEL_R_UpperArm", "SKEL_R_Forearm",
        "SKEL_R_Hand", "SKEL_L_Thigh", "SKEL_L_Calf", "SKEL_L_Foot", "SKEL_R_Thigh", "SKEL_R_Calf", "SKEL_R_Foot"
    };

    // ---------- conversion ----------

    /// <summary>
    /// Converts <paramref name="sourcePath"/> onto the GTA VI skeleton, scaled to the height of the character in
    /// <paramref name="targetGlb"/> (or left at its size when null), into <paramref name="outFolder"/>.
    /// <paramref name="boneMap"/> overrides names: source joint name to a canonical or SKEL_ name.
    /// </summary>
    public static ConversionResult Convert(string sourcePath, string? targetGlb, string outFolder, string outName,
        IReadOnlyDictionary<string, string>? boneMap = null)
    {
        var doc = GltfDocument.Load(sourcePath);
        var warnings = new List<string>();
        var skins = doc.Array("skins");
        if (skins.Count == 0)
            throw new InvalidDataException("The model has no skeleton (no glTF skin). Rig it in Blender first (for example with Mixamo's auto-rigger), then export a GLB.");
        if (skins.Count > 1)
            warnings.Add($"The model has {skins.Count} skins; only the first is used, meshes on the others keep their bones.");

        var skin = skins[0]!.AsObject();
        var joints = (skin["joints"] as JsonArray)!.Select(j => j!.GetValue<int>()).ToArray();
        var parents = doc.Parents();
        var original = joints.ToDictionary(j => j, doc.NodeName);

        // Source joint → GTA VI bone, by name; VRM humanoid tables override names.
        var target = new Dictionary<int, string?>();
        foreach (var j in joints) target[j] = Gta6Bone(Canonical(original[j]));
        ApplyVrm(doc, target);
        if (boneMap != null)
        {
            foreach (var j in joints)
            {
                if (!boneMap.TryGetValue(original[j], out var mapped)) continue;
                target[j] = string.IsNullOrWhiteSpace(mapped) ? null : mapped.StartsWith("SKEL_") ? mapped : Gta6Bone(Canonical(mapped));
            }
        }

        // One source joint per GTA VI bone: the first (closest to the root) keeps it.
        var taken = new Dictionary<string, int>();
        foreach (var j in joints.OrderBy(j => Depth(j, parents)))
        {
            if (target[j] is not string bone) continue;
            if (taken.ContainsKey(bone))
            {
                warnings.Add($"{original[j]} and {original[taken[bone]]} both map to {bone}; {original[j]} hands its weights to its parent.");
                target[j] = null;
            }
            else taken[bone] = j;
        }
        var missing = Required.Where(r => !taken.ContainsKey(r)).ToList();
        if (missing.Count > 0)
        {
            Directory.CreateDirectory(outFolder);
            File.WriteAllText(Path.Combine(outFolder, "bone-map-template.json"), JsonSerializer.Serialize(
                joints.ToDictionary(j => original[j], j => target[j] ?? ""), new JsonSerializerOptions { WriteIndented = true }));
        }
        if (missing.Count > 0)
            throw new InvalidDataException("These humanoid joints were not recognised: " + string.Join(", ", missing) +
                                           ". Edit bone-map-template.json (written beside the output) and choose it as the bone map.");

        // Unmapped joints: weights go to the nearest mapped ancestor.
        var mappings = new List<BoneMapping>();
        var resolved = new Dictionary<int, int>(); // source joint node → mapped joint node
        foreach (var j in joints)
        {
            if (target[j] != null) { resolved[j] = j; mappings.Add(new BoneMapping(original[j], target[j]!, "named")); continue; }
            int p = parents[j];
            while (p >= 0 && !(target.TryGetValue(p, out var t) && t != null)) p = parents[p];
            int fallback = p >= 0 ? p : taken["SKEL_Pelvis"];
            resolved[j] = fallback;
            mappings.Add(new BoneMapping(original[j], target[fallback]!, p >= 0 ? "nearest_mapped_ancestor" : "pelvis (no mapped ancestor)"));
        }

        // New joint list: the mapped joints, in source order. Rewrite JOINTS_0 / WEIGHTS_0 of every primitive on this skin.
        var kept = joints.Where(j => target[j] != null).ToList();
        var newIndex = kept.Select((node, i) => (node, i)).ToDictionary(x => x.node, x => x.i);
        var oldToNew = joints.Select(j => newIndex[resolved[j]]).ToArray();

        var extra = new MemoryStream();
        int extraBuffer = doc.Buffers.Count;
        var views = doc.Json["bufferViews"] as JsonArray ?? new JsonArray();
        doc.Json["bufferViews"] = views;
        var accessors = doc.Json["accessors"] as JsonArray ?? new JsonArray();
        doc.Json["accessors"] = accessors;

        int AddAccessor(byte[] data, int componentType, string type, int count, JsonArray? min = null, JsonArray? max = null)
        {
            while (extra.Length % 4 != 0) extra.WriteByte(0);
            views.Add(new JsonObject { ["buffer"] = extraBuffer, ["byteOffset"] = extra.Length, ["byteLength"] = data.Length });
            extra.Write(data);
            var accessor = new JsonObject { ["bufferView"] = views.Count - 1, ["componentType"] = componentType, ["type"] = type, ["count"] = count };
            if (min != null) accessor["min"] = min;
            if (max != null) accessor["max"] = max;
            accessors.Add(accessor);
            return accessors.Count - 1;
        }

        // Scale: the target character's height (head joint above the feet) over the source's.
        var world = doc.WorldMatrices();
        float sourceHeight = Height(world[taken["SKEL_Head"]].Translation, world[taken["SKEL_L_Foot"]].Translation, world[taken["SKEL_R_Foot"]].Translation);
        float scale = 1f;
        if (targetGlb != null)
        {
            var t = GltfDocument.Load(targetGlb);
            var tw = t.WorldMatrices();
            int Find(string n) => Enumerable.Range(0, t.Array("nodes").Count).FirstOrDefault(i => t.NodeName(i) == n, -1);
            int head = Find("SKEL_Head"), lf = Find("SKEL_L_Foot"), rf = Find("SKEL_R_Foot");
            if (head >= 0 && lf >= 0 && rf >= 0 && sourceHeight > 1e-6f)
            {
                float targetHeight = Height(tw[head].Translation, tw[lf].Translation, tw[rf].Translation);
                scale = targetHeight / sourceHeight;
            }
            else warnings.Add("The target has no SKEL_Head / SKEL_*_Foot joints: the model keeps its own size.");
        }
        else if (sourceHeight is < 0.5f or > 3f)
        {
            // No target: bring obviously wrong units (centimetres, or tiny exports) to about 1.55 m head height.
            scale = 1.55f / sourceHeight;
            warnings.Add($"The head is {sourceHeight:0.###} units above the feet; scaled by {scale:0.####} to human size.");
        }

        int vertices = 0, triangles = 0;
        var nodes = doc.Array("nodes");
        var meshesDone = new HashSet<int>();
        for (int n = 0; n < nodes.Count; n++)
        {
            var node = nodes[n]!.AsObject();
            if (node["mesh"] is not JsonNode meshRef) continue;
            int meshIndex = meshRef.GetValue<int>();
            bool onSkin = node["skin"]?.GetValue<int>() == 0;
            if (!meshesDone.Add(meshIndex)) continue;
            var mesh = doc.Array("meshes")[meshIndex]!.AsObject();
            foreach (var primNode in (mesh["primitives"] as JsonArray)!)
            {
                var prim = primNode!.AsObject();
                var attributes = prim["attributes"]!.AsObject();

                // Positions, scaled.
                if (attributes["POSITION"] is JsonNode posRef)
                {
                    var pos = doc.ReadFloats(posRef.GetValue<int>(), out _);
                    vertices += pos.Length / 3;
                    for (int i = 0; i < pos.Length; i++) pos[i] *= scale;
                    attributes["POSITION"] = AddAccessor(FloatBytes(pos), 5126, "VEC3", pos.Length / 3, MinMax(pos, true), MinMax(pos, false));
                }
                if (prim["indices"] is JsonNode iRef)
                    triangles += doc.Array("accessors")[iRef.GetValue<int>()]!["count"]!.GetValue<int>() / 3;
                if (prim["targets"] is JsonArray targets)
                {
                    foreach (var tNode in targets)
                    {
                        if (tNode?["POSITION"] is not JsonNode tp) continue;
                        var delta = doc.ReadFloats(tp.GetValue<int>(), out _);
                        for (int i = 0; i < delta.Length; i++) delta[i] *= scale;
                        tNode.AsObject()["POSITION"] = AddAccessor(FloatBytes(delta), 5126, "VEC3", delta.Length / 3, MinMax(delta, true), MinMax(delta, false));
                    }
                }

                if (!onSkin || attributes["JOINTS_0"] is not JsonNode jRef || attributes["WEIGHTS_0"] is not JsonNode wRef) continue;
                // Merge the weights of each vertex by their new joint; keep the four largest, normalised.
                var js = doc.ReadInts(jRef.GetValue<int>());
                var ws = doc.ReadFloats(wRef.GetValue<int>(), out _);
                int[]? js1 = attributes["JOINTS_1"] is JsonNode j1 ? doc.ReadInts(j1.GetValue<int>()) : null;
                float[]? ws1 = attributes["WEIGHTS_1"] is JsonNode w1 ? doc.ReadFloats(w1.GetValue<int>(), out _) : null;
                int count = js.Length / 4;
                var outJ = new ushort[count * 4];
                var outW = new float[count * 4];
                var acc = new Dictionary<int, float>(8);
                for (int v = 0; v < count; v++)
                {
                    acc.Clear();
                    void Take(int[] jj, float[] ww)
                    {
                        for (int k = 0; k < 4; k++)
                        {
                            float w = ww[v * 4 + k];
                            if (w <= 0) continue;
                            int src = jj[v * 4 + k];
                            int dst = src < oldToNew.Length ? oldToNew[src] : 0;
                            acc[dst] = acc.GetValueOrDefault(dst) + w;
                        }
                    }
                    Take(js, ws);
                    if (js1 != null && ws1 != null) Take(js1, ws1);
                    var top = acc.OrderByDescending(kv => kv.Value).Take(4).ToList();
                    float sum = top.Sum(kv => kv.Value);
                    if (sum <= 0) { outJ[v * 4] = (ushort)newIndex[taken["SKEL_Pelvis"]]; outW[v * 4] = 1; continue; }
                    for (int k = 0; k < top.Count; k++)
                    {
                        outJ[v * 4 + k] = (ushort)top[k].Key;
                        outW[v * 4 + k] = top[k].Value / sum;
                    }
                }
                var jBytes = new byte[outJ.Length * 2];
                Buffer.BlockCopy(outJ, 0, jBytes, 0, jBytes.Length);
                attributes["JOINTS_0"] = AddAccessor(jBytes, 5123, "VEC4", count);
                attributes["WEIGHTS_0"] = AddAccessor(FloatBytes(outW), 5126, "VEC4", count);
                attributes.Remove("JOINTS_1");
                attributes.Remove("WEIGHTS_1");
            }
        }

        // Inverse bind matrices of the kept joints, with translations scaled.
        var ibm = new float[kept.Count * 16];
        float[]? oldIbm = skin["inverseBindMatrices"] is JsonNode ibmRef ? doc.ReadFloats(ibmRef.GetValue<int>(), out _) : null;
        for (int k = 0; k < kept.Count; k++)
        {
            int oldIndex = Array.IndexOf(joints, kept[k]);
            Matrix4x4 m;
            if (oldIbm != null)
            {
                var f = oldIbm.AsSpan(oldIndex * 16, 16);
                m = new Matrix4x4(f[0], f[1], f[2], f[3], f[4], f[5], f[6], f[7], f[8], f[9], f[10], f[11], f[12], f[13], f[14], f[15]);
            }
            else
            {
                Matrix4x4.Invert(world[kept[k]], out m);
                if (k == 0) warnings.Add("The skin had no inverse bind matrices; they were made from the rest pose.");
            }
            m.M41 *= scale; m.M42 *= scale; m.M43 *= scale;
            WriteMatrix(ibm, k, m);
        }
        skin["inverseBindMatrices"] = AddAccessor(FloatBytes(ibm), 5126, "MAT4", kept.Count);
        skin["joints"] = new JsonArray(kept.Select(k => (JsonNode)k).ToArray());
        if (skin["skeleton"] is JsonNode sk && target.TryGetValue(sk.GetValue<int>(), out var skT) && skT == null) skin.Remove("skeleton");

        // Node translations scaled; mapped joints renamed, the others keep their names under a src_ prefix.
        for (int n = 0; n < nodes.Count; n++)
        {
            var node = nodes[n]!.AsObject();
            if (node["translation"] is JsonArray t)
                node["translation"] = new JsonArray(t[0]!.GetValue<float>() * scale, t[1]!.GetValue<float>() * scale, t[2]!.GetValue<float>() * scale);
            if (node["matrix"] is JsonArray mtx && mtx.Count == 16)
            {
                var f = mtx.Select(x => x!.GetValue<float>()).ToArray();
                f[12] *= scale; f[13] *= scale; f[14] *= scale;
                node["matrix"] = new JsonArray(f.Select(x => (JsonNode)x).ToArray());
            }
            if (target.TryGetValue(n, out var bone))
                node["name"] = bone ?? "src_" + original[n];
        }

        // Animations would no longer match the renamed, re-weighted rig: they are dropped.
        if (doc.Json["animations"] is JsonArray anims && anims.Count > 0)
        {
            warnings.Add($"{anims.Count} animation(s) of the source were left out.");
            doc.Json.Remove("animations");
        }

        var asset = doc.Json["asset"] as JsonObject ?? new JsonObject();
        asset["generator"] = "Vice City Studio character converter";
        asset["version"] = "2.0";
        doc.Json["asset"] = asset;
        doc.Buffers.Add(extra.ToArray());
        if (doc.Json["buffers"] is JsonArray buffers) buffers.Add(new JsonObject { ["byteLength"] = extra.Length });

        Directory.CreateDirectory(outFolder);
        var outGlb = Path.Combine(outFolder, outName + "_gta6.glb");
        doc.SaveGlb(outGlb);

        var json = new JsonSerializerOptions { WriteIndented = true };
        var boneMapFile = Path.Combine(outFolder, "bone-map.json");
        File.WriteAllText(boneMapFile, JsonSerializer.Serialize(mappings.Select(m => new { source = m.Source, target = m.Target, rule = m.Rule }), json));
        var templateFile = Path.Combine(outFolder, "bone-map-template.json");
        File.WriteAllText(templateFile, JsonSerializer.Serialize(
            joints.ToDictionary(j => original[j], j => target[j] ?? ""), json));

        var report = new StringBuilder();
        report.AppendLine($"Source:  {sourcePath}");
        report.AppendLine($"Target:  {targetGlb ?? "(none: own size)"}");
        report.AppendLine($"Output:  {outGlb}");
        report.AppendLine($"Scale:   {scale:0.#####}");
        report.AppendLine($"Joints:  {joints.Length} in the source, {kept.Count} on GTA VI bones, {joints.Length - kept.Count} folded into a parent");
        report.AppendLine($"Mesh:    {vertices:N0} vertices, {triangles:N0} triangles");
        foreach (var w in warnings) report.AppendLine("Note:    " + w);
        report.AppendLine();
        foreach (var m in mappings) report.AppendLine($"{m.Source,-40} -> {m.Target,-22} {m.Rule}");
        var reportFile = Path.Combine(outFolder, "conversion-report.txt");
        File.WriteAllText(reportFile, report.ToString());

        return new ConversionResult
        {
            OutputGlb = outGlb,
            BoneMapFile = boneMapFile,
            TemplateFile = templateFile,
            ReportFile = reportFile,
            Mappings = mappings,
            Warnings = warnings,
            Scale = scale,
            Vertices = vertices,
            Triangles = triangles
        };
    }

    private static void ApplyVrm(GltfDocument doc, Dictionary<int, string?> target)
    {
        var ext = doc.Json["extensions"] as JsonObject;
        if (ext?["VRMC_vrm"]?["humanoid"]?["humanBones"] is JsonObject bones1)
        {
            foreach (var kv in bones1)
                if (kv.Value?["node"] is JsonNode n && target.ContainsKey(n.GetValue<int>()))
                    target[n.GetValue<int>()] = Gta6Bone(Canonical(kv.Key)) ?? target[n.GetValue<int>()];
        }
        if (ext?["VRM"]?["humanoid"]?["humanBones"] is JsonArray bones0)
        {
            foreach (var b in bones0)
                if (b?["node"] is JsonNode n && b["bone"] is JsonNode bone && target.ContainsKey(n.GetValue<int>()))
                    target[n.GetValue<int>()] = Gta6Bone(Canonical(bone.GetValue<string>())) ?? target[n.GetValue<int>()];
        }
    }

    private static int Depth(int node, int[] parents)
    {
        int d = 0;
        while (parents[node] >= 0) { node = parents[node]; d++; }
        return d;
    }

    private static float Height(Vector3 head, Vector3 leftFoot, Vector3 rightFoot) =>
        head.Y - Math.Min(leftFoot.Y, rightFoot.Y);

    private static byte[] FloatBytes(float[] values)
    {
        var bytes = new byte[values.Length * 4];
        Buffer.BlockCopy(values, 0, bytes, 0, bytes.Length);
        return bytes;
    }

    private static JsonArray MinMax(float[] vec3, bool min)
    {
        float x = min ? float.MaxValue : float.MinValue, y = x, z = x;
        for (int i = 0; i + 2 < vec3.Length; i += 3)
        {
            if (min) { x = Math.Min(x, vec3[i]); y = Math.Min(y, vec3[i + 1]); z = Math.Min(z, vec3[i + 2]); }
            else { x = Math.Max(x, vec3[i]); y = Math.Max(y, vec3[i + 1]); z = Math.Max(z, vec3[i + 2]); }
        }
        if (vec3.Length == 0) x = y = z = 0;
        return new JsonArray(x, y, z);
    }

    private static void WriteMatrix(float[] into, int index, Matrix4x4 m)
    {
        var values = new[] { m.M11, m.M12, m.M13, m.M14, m.M21, m.M22, m.M23, m.M24, m.M31, m.M32, m.M33, m.M34, m.M41, m.M42, m.M43, m.M44 };
        Array.Copy(values, 0, into, index * 16, 16);
    }

    /// <summary>Reads a bone map: a JSON object of source joint names to canonical or SKEL_ names.</summary>
    public static Dictionary<string, string> LoadBoneMap(string path)
    {
        var node = JsonNode.Parse(File.ReadAllText(path)) as JsonObject
                   ?? throw new InvalidDataException("A bone map is a JSON object: source joint name → target name.");
        return node.ToDictionary(kv => kv.Key, kv => kv.Value?.GetValue<string>() ?? "");
    }
}
