using System.Text.Json.Nodes;

namespace GTA6TechStudio.Models;

/// <summary>One entry of an RPF9 archive, as vicerpf lists it.</summary>
public sealed class ArchiveItem
{
    /// <summary>Full path from the game folder: packs.rpf/pack/.../cs_billy_head_000.zdd</summary>
    public string Path { get; init; } = "";
    public string? Name { get; init; }
    public string Hash { get; init; } = "";
    public ulong Size { get; init; }
    public ulong Stored { get; init; }
    public ulong Offset { get; init; }
    public bool Encrypted { get; init; }
    /// <summary>A resource's virtual (structure) block size in bytes; 0 for other entries.</summary>
    public ulong Virtual { get; init; }

    /// <summary>The last part of the path.</summary>
    public string FileName
    {
        get
        {
            var at = Path.LastIndexOf('/');
            return at < 0 ? Path : Path[(at + 1)..];
        }
    }

    /// <summary>The path without the file name.</summary>
    public string Folder
    {
        get
        {
            var at = Path.LastIndexOf('/');
            return at < 0 ? "" : Path[..at];
        }
    }

    public string Extension
    {
        get
        {
            var name = FileName;
            var dot = name.LastIndexOf('.');
            return dot < 0 ? "" : name[(dot + 1)..].ToLowerInvariant();
        }
    }

    public bool IsArchive => Extension == "rpf";

    /// <summary>
    /// Models: .zdr (drawable), .zdd (drawable dictionary), .zft (fragment). The letter before the type is the
    /// platform's: z for Xbox Series, p for PlayStation 5, y for PC.
    /// </summary>
    public bool IsModel => Extension is "zdr" or "zdd" or "zft" or "pdr" or "pdd" or "pft" or "ydr" or "ydd" or "yft";

    public bool IsTexture => Extension is "ztd" or "ptd" or "ytd" or "ttpf" or "dds" or "png";

    public string TypeName => Extension switch
    {
        "rpf" => "Archive",
        "zdr" or "pdr" or "ydr" => "Drawable",
        "zdd" or "pdd" or "ydd" => "Drawable Dictionary",
        "zft" or "pft" or "yft" => "Fragment",
        "ztd" or "ptd" or "ytd" => "Texture Dictionary",
        "zcd" or "pcd" or "ycd" => "Clip Dictionary",
        "zbn" or "pbn" or "ybn" => "Collision",
        "zmap" or "pmap" or "ymap" => "Map",
        "ztyp" or "ptyp" or "ytyp" => "Archetypes",
        "zmt" or "pmt" or "ymt" => "Metadata",
        "zld" or "pld" or "yld" => "Cloth",
        "awc" => "Audio",
        "ttpf" => "Texture Store",
        "xml" => "XML",
        "json" => "JSON",
        "txt" => "Text",
        "bik" => "Video",
        "" => Name == null ? "Unnamed" : "File",
        _ => Extension.ToUpperInvariant()
    };

    public string Glyph => Extension switch
    {
        "rpf" => "",
        "zdr" or "zdd" or "zft" or "pdr" or "pdd" or "pft" or "ydr" or "ydd" or "yft" => "",
        "ztd" or "ptd" or "ytd" or "ttpf" or "dds" or "png" => "",
        "awc" => "",
        "bik" => "",
        "zcd" or "pcd" or "ycd" => "",
        _ => ""
    };

    public string SizeText => FormatSize(Size);

    public static string FormatSize(ulong bytes)
    {
        string[] units = { "B", "KB", "MB", "GB" };
        double value = bytes;
        int unit = 0;
        while (value >= 1024 && unit < units.Length - 1)
        {
            value /= 1024;
            unit++;
        }
        return unit == 0 ? $"{bytes} B" : $"{value:0.#} {units[unit]}";
    }

    public static ArchiveItem FromJson(JsonObject o) => new()
    {
        Path = o["path"]?.GetValue<string>() ?? "",
        Name = o["name"]?.GetValue<string>(),
        Hash = o["hash"]?.GetValue<string>() ?? "",
        Size = o["size"]?.GetValue<ulong>() ?? 0,
        Stored = o["stored"]?.GetValue<ulong>() ?? 0,
        Offset = o["offset"]?.GetValue<ulong>() ?? 0,
        Encrypted = o["encrypted"]?.GetValue<bool>() ?? false,
        Virtual = o["virtual"]?.GetValue<ulong>() ?? 0
    };
}
