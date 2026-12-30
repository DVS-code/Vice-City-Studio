using System.Numerics;
using System.Text.Json.Serialization;

namespace GTA6TechStudio.Services.World;

/// <summary>An interior of the world, as the backend's `interior` tells it. Matrices are the view's (Y up), the boxes of the rooms the definition's own (Z up).</summary>
public sealed class WorldInterior
{
    public sealed record Thing(int At, int? Set, string Name, uint Archetype, ulong? Key, int? Room, float[] Matrix, float[] Position, bool Hidden, Beside[]? Also = null)
    {
        [JsonIgnore] public Matrix4x4 Place { get; } = Read(Matrix);
    }

    /// <summary>What a map file has in a thing's place for those who look from far away. <paramref name="Placed"/>: the copy of the interior it belongs to.</summary>
    public sealed record Beside(string File, string Kind, uint Archetype, float[] Position, float[] Placed);

    public sealed record Room(string Name, float[] Min, float[] Max, int Things);
    public sealed record Group(string Name, int Things);
    public sealed record Lamp(int Thing, float[] At, float[] Along, uint Colour, uint Kind, float Intensity, float Range, float Inner, float Outer, bool Night);

    public sealed record Passing(ulong Key, float[] Position);

    public string Name { get; init; } = "";
    /// <summary>The game's path of its definition; none when that isn't known, and then it can't be edited.</summary>
    public string? File { get; init; }
    public uint Archetype { get; init; }
    [JsonPropertyName("placed")] public float[] PlacedBy { get; init; } = Array.Empty<float>();
    public int Copies { get; init; } = 1;
    public Room[] Rooms { get; init; } = Array.Empty<Room>();
    public Group[] Sets { get; init; } = Array.Empty<Group>();
    public Thing[] Things { get; init; } = Array.Empty<Thing>();
    public Lamp[] Lamps { get; init; } = Array.Empty<Lamp>();
    /// <summary>What map files put in and about it for a part of the story only.</summary>
    public Passing[] Story { get; init; } = Array.Empty<Passing>();
    private ILookup<ulong, Vector3>? _story;

    public bool IsPassing(ulong key, Vector3 at)
    {
        _story ??= Story.ToLookup(p => p.Key, p => FlyCamera.FromGame(new(p.Position[0], p.Position[1], p.Position[2])));
        foreach (var p in _story[key]) if (Vector3.DistanceSquared(at, p) < 0.0025f) return true;
        return false;
    }

    private ILookup<uint, Thing>? _byModel;

    /// <summary>
    /// A thing and the same one in other groups: many have it once more at the very same spot, and which of them the game shows is up to it (seen
    /// in the game, 2026-12-30). What is in the interior's own list comes first.
    /// </summary>
    public IEnumerable<Thing> Same(Thing thing)
    {
        _byModel ??= Things.ToLookup(t => t.Archetype);
        return _byModel[thing.Archetype].Where(t => t == thing || MapEdits.Near(t.Place, thing.Place)).DistinctBy(t => t.Set).OrderBy(t => t.Set ?? -1);
    }

    /// <summary>The groups that are shown: the game's scripts switch them on.</summary>
    [JsonIgnore] public HashSet<int> Shown { get; } = new();

    private Matrix4x4? _placed, _back;
    [JsonIgnore] public Matrix4x4 Placed => _placed ??= Read(PlacedBy);

    internal static Matrix4x4 Read(float[] f) => new(f[0], f[1], f[2], f[3], f[4], f[5], f[6], f[7], f[8], f[9], f[10], f[11], f[12], f[13], f[14], f[15]);

    private Vector3 Own(Vector3 at)
    {
        if (_back == null) _back = Matrix4x4.Invert(Placed, out var back) ? back : Matrix4x4.Identity;
        return FlyCamera.ToGame(Vector3.Transform(at, _back.Value));
    }

    /// <summary>Places over the floors of its rooms, some six metres apart: where lamps would hang.</summary>
    public IEnumerable<Vector3> Middles()
    {
        for (int k = 0; k < Rooms.Length; k++)
        {
            var r = Rooms[k];
            float wide = r.Max[0] - r.Min[0], deep = r.Max[1] - r.Min[1], high = r.Max[2] - r.Min[2];
            if (high < 1 || wide > 200 || deep > 200) continue;
            int across = Math.Max(1, (int)MathF.Round(wide / 6)), along = Math.Max(1, (int)MathF.Round(deep / 6));
            for (int x = 0; x < across; x++)
                for (int y = 0; y < along; y++)
                {
                    var at = Vector3.Transform(FlyCamera.FromGame(new(r.Min[0] + wide * (x + 0.5f) / across, r.Min[1] + deep * (y + 0.5f) / along, r.Min[2] + MathF.Min(high * 0.75f, 2.2f))), Placed);
                    if (RoomAt(at) == k) yield return at;
                }
        }
    }

    private static float Away(Room r, Vector3 own)
    {
        Vector3 lo = new(r.Min[0], r.Min[1], r.Min[2]), hi = new(r.Max[0], r.Max[1], r.Max[2]);
        return hi == lo ? float.MaxValue : Vector3.Distance(own, Vector3.Clamp(own, lo, hi));
    }

    private static float Size(Room r) => (r.Max[0] - r.Min[0]) * (r.Max[1] - r.Min[1]) * (r.Max[2] - r.Min[2]);

    /// <summary>How far a place of the view is from its rooms: 0 inside.</summary>
    public float Away(Vector3 at)
    {
        var own = Own(at);
        return Rooms.Length == 0 ? Vector3.Distance(at, Placed.Translation) : Rooms.Min(r => Away(r, own));
    }

    /// <summary>The room a place is in, the smallest where several overlap; -1 for none.</summary>
    public int RoomAt(Vector3 at)
    {
        var own = Own(at);
        return Rooms.Select((r, i) => (r, i)).Where(x => Away(x.r, own) == 0).OrderBy(x => Size(x.r)).Select(x => x.i).FirstOrDefault(-1);
    }

    /// <summary>Where to look at it from: a corner of its largest room, at the height of a person's eyes, towards the middle.</summary>
    public (Vector3 Eye, Vector3 Middle) View()
    {
        var room = Rooms.Where(r => Size(r) > 0.001f).MaxBy(r => r.Things * MathF.Min(Size(r), 2000));
        if (room == null) return (Placed.Translation + new Vector3(0, 1.7f, 0), Placed.Translation + new Vector3(1, 1.6f, 0));
        // where most of its things are: the box can reach far out of the building
        var things = Things.Where(t => t.Set == null && t.Room is { } at && Rooms[at] == room && !Building.Is(t.Name) && Vector3.Distance(t.Place.Translation, Placed.Translation) > 0.5f).Select(t => t.Place.Translation).ToList();
        float Middle(Func<Vector3, float> of) => things.Select(of).Order().ElementAt(things.Count / 2);
        var middle = things.Count == 0 ? Placed.Translation : new Vector3(Middle(v => v.X), 0, Middle(v => v.Z));
        middle.Y = things.Count == 0 ? Placed.Translation.Y + 1.5f : things.Select(v => v.Y).Order().ElementAt(things.Count / 5) + 1.3f;
        float reach = MathF.Min(MathF.Min(room.Max[0] - room.Min[0], room.Max[1] - room.Min[1]) * 0.3f, 6);
        return (middle + new Vector3(reach * 0.7f, 0.5f, reach * 0.7f), middle);
    }
}
