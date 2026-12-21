using System.Numerics;

namespace GTA6TechStudio.Services;

/// <summary>Facts read from an imported car, kept separate from donor/project state.</summary>
public sealed record CarWorkshopStats(
    int Vertices,
    int Triangles,
    int Parts,
    int Materials,
    float Length,
    float Width,
    float Height,
    int Wheels,
    float? Wheelbase,
    float? Track,
    int InteriorTriangles,
    float UnitMetres,
    bool UnitWasDeclared)
{
    public string Units => UnitWasDeclared ? $"1 unit = {UnitMetres:0.###} m" : "units assumed metres";
}

/// <summary>The decoded imported model and its report; no game or donor data is changed.</summary>
public sealed record CarWorkshopSnapshot(GltfDocument Document, ViewScene Scene, CarWorkshopStats Stats);

public static class CarWorkshopReport
{
    /// <summary>Reads the model once for both the preview and the stats panel.</summary>
    public static CarWorkshopSnapshot Read(string path)
    {
        var document = GltfDocument.Load(path);
        var scene = SceneBuilder.Build(document);
        return new CarWorkshopSnapshot(document, scene, Stats(scene, Unit(document)));
    }

    private static (float Metres, bool Declared) Unit(GltfDocument document)
    {
        var asset = document.Json["asset"] as System.Text.Json.Nodes.JsonObject;
        var unit = asset?["unit"] as System.Text.Json.Nodes.JsonObject;
        if (TryMeter(unit?["meter"], out var metres))
            return (metres, true);
        // A few exporters put the same declaration in asset.extras.unit.
        var extras = asset?["extras"] as System.Text.Json.Nodes.JsonObject;
        unit = extras?["unit"] as System.Text.Json.Nodes.JsonObject;
        if (TryMeter(unit?["meter"], out metres))
            return (metres, true);
        return (1, false);
    }

    private static bool TryMeter(System.Text.Json.Nodes.JsonNode? node, out float metres)
    {
        try
        {
            metres = node?.GetValue<float>() ?? 0;
            return float.IsFinite(metres) && metres > 0;
        }
        catch (Exception) when (node != null)
        {
            metres = 0;
            return false;
        }
    }

    private static CarWorkshopStats Stats(ViewScene scene, (float Metres, bool Declared) unit)
    {
        var min = new Vector3(scene.Bounds.Minimum.X, scene.Bounds.Minimum.Y, scene.Bounds.Minimum.Z);
        var max = new Vector3(scene.Bounds.Maximum.X, scene.Bounds.Maximum.Y, scene.Bounds.Maximum.Z);
        var wheels = scene.Meshes.Where(m => IsWheel(m.Piece)).GroupBy(m => m.Piece, StringComparer.OrdinalIgnoreCase)
            .Select(g => g.Select(m => m.Geometry.Bound).Aggregate((a, b) => new SharpDX.BoundingBox(
                Vector3.Min(new Vector3(a.Minimum.X, a.Minimum.Y, a.Minimum.Z), new Vector3(b.Minimum.X, b.Minimum.Y, b.Minimum.Z)).ToSharp(),
                Vector3.Max(new Vector3(a.Maximum.X, a.Maximum.Y, a.Maximum.Z), new Vector3(b.Maximum.X, b.Maximum.Y, b.Maximum.Z)).ToSharp())))
            .Select(b => new Vector3((b.Minimum.X + b.Maximum.X) / 2, (b.Minimum.Y + b.Maximum.Y) / 2, (b.Minimum.Z + b.Maximum.Z) / 2))
            .ToList();
        float? wheelbase = wheels.Count >= 2 ? (wheels.Max(p => p.Z) - wheels.Min(p => p.Z)) * unit.Metres : null;
        float? track = wheels.Count >= 2 ? (wheels.Max(p => p.X) - wheels.Min(p => p.X)) * unit.Metres : null;
        return new CarWorkshopStats(
            scene.TotalVertices,
            scene.TotalTriangles,
            scene.Meshes.Select(m => m.Piece).Distinct(StringComparer.OrdinalIgnoreCase).Count(),
            scene.Materials.Count,
            (max.Z - min.Z) * unit.Metres,
            (max.X - min.X) * unit.Metres,
            (max.Y - min.Y) * unit.Metres,
            wheels.Count,
            wheelbase,
            track,
            scene.Meshes.Where(m => IsInterior(m.Piece)).Sum(m => m.Triangles),
            unit.Metres,
            unit.Declared);
    }

    private static bool IsWheel(string name)
    {
        var text = name.ToLowerInvariant();
        return text.Contains("wheel") || text.Contains("tyre") || text.Contains("tire") || text.Contains("rim");
    }

    private static bool IsInterior(string name)
    {
        var text = name.ToLowerInvariant();
        return text.Contains("interior") || text.Contains("cabin") || text.Contains("dashboard") || text.Contains("cockpit") || text.Contains("seat") || text.Contains("steering");
    }

    private static SharpDX.Vector3 ToSharp(this Vector3 value) => new(value.X, value.Y, value.Z);
}
