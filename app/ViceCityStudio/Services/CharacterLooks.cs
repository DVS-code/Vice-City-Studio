using System.Text.Json;

namespace GTA6TechStudio.Services;

/// <summary>A saved character appearance. It is project data until a character-resource writer exists.</summary>
public sealed record CharacterLook
{
    public string Name { get; init; } = "";
    public string Character { get; init; } = "";
    public List<ulong> Parts { get; init; } = new();
    public int Outfit { get; init; }
    public bool Hair { get; init; } = true;
}

/// <summary>Saved looks for the Character Editor, kept separate from stock archives.</summary>
public sealed class CharacterLooks
{
    public const string FileName = "character-looks.json";
    private static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web) { WriteIndented = true };
    private readonly List<CharacterLook> _looks = new();

    public IReadOnlyList<CharacterLook> Looks => _looks;
    public bool Unsaved { get; private set; }

    public void Load(string folder)
    {
        _looks.Clear();
        var file = Path.Combine(folder, FileName);
        if (File.Exists(file))
        {
            try { _looks.AddRange(JsonSerializer.Deserialize<List<CharacterLook>>(File.ReadAllText(file), Json) ?? new()); }
            catch (JsonException ex) { App.Log($"{file}: {ex.Message}"); }
        }
        Unsaved = false;
    }

    public void Save(string name, string character, IEnumerable<ulong> parts, int outfit)
    {
        var look = new CharacterLook { Name = name.Trim(), Character = character, Parts = parts.ToList(), Outfit = outfit };
        if (look.Name.Length == 0) throw new ArgumentException("Give the look a name.", nameof(name));
        var index = _looks.FindIndex(x => x.Character == look.Character && x.Name.Equals(look.Name, StringComparison.OrdinalIgnoreCase));
        if (index >= 0) _looks[index] = look;
        else _looks.Add(look);
        Unsaved = true;
    }

    public bool Has(string character, string name) => _looks.Any(l => l.Character == character && l.Name.Equals(name, StringComparison.OrdinalIgnoreCase));

    /// <summary><paramref name="name"/>, with a number when the character has a look of that name.</summary>
    public string Free(string character, string name)
    {
        var free = name;
        for (int i = 2; Has(character, free); i++) free = $"{name} {i}";
        return free;
    }

    public void Remove(CharacterLook look)
    {
        if (_looks.Remove(look)) Unsaved = true;
    }

    public async Task SaveAsync(string folder)
    {
        Directory.CreateDirectory(folder);
        var file = Path.Combine(folder, FileName);
        // what is changed while this is written stays unsaved
        Unsaved = false;
        try
        {
            await WriteAsync(file);
        }
        catch { Unsaved = true; throw; }
    }

    private async Task WriteAsync(string file)
    {
        if (_looks.Count == 0)
        {
            if (File.Exists(file)) File.Delete(file);
        }
        else
        {
            await ProjectFile.WriteAsync(file, JsonSerializer.Serialize(_looks, Json));
        }
    }
}
