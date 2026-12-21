using System.Text.Json.Serialization;

namespace GTA6TechStudio.Models;

/// <summary>A character, an animal or a ped model (gta6ts-core characters).</summary>
public sealed class CharacterInfo
{
    public string Name { get; set; } = "";
    public string Kind { get; set; } = "";
    public int Parts { get; set; }
    public int DefaultParts { get; set; }
    public string? Display { get; set; }
    public int Outfits { get; set; }
    public bool Uncertain { get; set; }

    [JsonIgnore]
    public string Title => string.IsNullOrWhiteSpace(Display) ? Name : $"{Display}  ({Name})";

    [JsonIgnore]
    public string Subtitle
    {
        get
        {
            var kind = Kind switch { "character" => "Character", "animal" => "Animal", "model" => "Ped model", _ => Kind };
            var parts = Parts > 0 ? $" · {Parts} parts" : "";
            var outfits = Outfits > 0 ? $" · {Outfits} outfits" : "";
            return kind + parts + outfits + (Uncertain ? " · name uncertain" : "");
        }
    }

    [JsonIgnore]
    public string Glyph => Kind switch { "animal" => "", "model" => "", _ => "" };
}

public sealed class CharacterParts
{
    public List<CharacterPart> Parts { get; set; } = new();
    public List<CharacterLook> Outfits { get; set; } = new();
    public string? OutfitsNote { get; set; }
}

public sealed class CharacterPart
{
    public ulong Offset { get; set; }
    public string Name { get; set; } = "";
    public string Group { get; set; } = "";
    public string Label { get; set; } = "";
    public bool Default { get; set; }
}

public sealed class CharacterLook
{
    public string Label { get; set; } = "";
    public List<ulong> Parts { get; set; } = new();
}

public sealed class MaterialReport
{
    public int Index { get; set; }
    public string Shader { get; set; } = "";
    public string? Class { get; set; }
    public List<TextureSlot> Textures { get; set; } = new();
}

public sealed class TextureSlot
{
    public string Slot { get; set; } = "";
    public string? Role { get; set; }
    public string Status { get; set; } = "";
    public string? File { get; set; }
    public ulong? Width { get; set; }
    public ulong? Height { get; set; }
    public string? Format { get; set; }
}
