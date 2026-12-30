using System.Globalization;
using System.Text.RegularExpressions;

namespace GTA6TechStudio.Services.World;

/// <summary>
/// What of an interior is the building, by its name: its own models are named by hand and nothing in the files says so. After the rules the
/// owner's Iron Man mod found for the tower's apartment (its tower/inside/clear.py), made general and held against the names in all 1,356
/// interiors (`what_stands_in_them_all` in the backend lists them): "bed" can be the bedroom, and most bare rooms are called `_shl`.
/// </summary>
public static partial class Building
{
    [GeneratedRegex(
        // walls, floors and ceilings
        @"shell|(^|_)rooms?(_|\d|$)|ceiling|column|pillar|structure|struct(_|\d|$)|(^|_)floors?(_|\d|$)|^(?!prop_)\w*_walls?(_|\d|$)|slab|beams?(_|\d|$)|concrete|mezzanine|_mezza(_|$)|platform|partition|turntable|(^|_)roof"
        + @"|_panels|_pannel|^(?!prop_|mint_)\w*(?<!control)_panel(_\d+)*$|marble_panel|tile_joint|gapfill|grout|_seams?(_|\d|$)|skirting|baseboard|coving|cornice|moulding|(^|_)trims?(_|\d|$)|chimney"
        // the same words as the game shortens them, in names of buildings alone
        + @"|^(?!prop_|mint_|gmt_|veg_)\w*(?<!^fh)_(shl|elvtrshft|truss|tile|det|dtl|elev|skirt|carpet|edges|slats|insul|geo|win\d*|\d*ceil(det)?|e\d(_bespoke)?$|backarea)(_|\d|$)|_sl_burnt|shlell"
        // ways, doors and windows
        + @"|stair|(^|_)steps?(_|$)|balustrade|railing|handrail|elevator|(^|_)shaft|door|window|glazing|blinds|(^|_|roller)blind(_|\d|$)|curtain|shutter|hatch|skylight|mirror|glassfloor|glass_floor|glass_frag|_glass(_\d+|_[a-z])?$"
        + @"|(spa|pool|hot_?tub|bath|fountain)_water(_\d+)*$"
        // lamps and what carries the light
        + @"|_lp$|(^|_)lights?(_|\d|$)|light(ing|_)|lightpanels|gi_?pxy|proxy|reflection|occl|bounding"
        // what is fixed to it
        + @"|hvac|vent_|_vent|sprinkler|alarm|smoke|cctv|fob_scanner|card_?reader|keypad|socket|switch|fuse_?box|(^|_)pipes?(_|\d|$)|duct|_control_\d|wayfinder|vehicle_(route|spot)|blends?(_|\d|$)|detail(_|\d|$|s|mesh|ceil)|_col$|collision")]
    private static partial Regex Words();

    // these have such a word in their name and are not; but the shell and the light of a room called so are
    [GeneratedRegex(
        @"^(?!.*(_(lp|shl(_\d+)*)$|car_turntable)).*((spa|sauna|toilet|ensuite|bed|sofa|games|kitchen|bar)\w*_blends?|art_elevator|fridge|cabinet|cupboard|wardrobe|(?<![a-z])locker(?!_?room)|floor_?lamp|lamp_floor|speaker"
        + @"|_art(_|\d|$)|picture|poster|doormat|door_mat|(^|_)rug|wall_?clock|animated_dancefloor|wine|room(shell_\d+)?_bed_(mess\w*|\d+)$|sofa|(?<!s)table|chair)")]
    private static partial Regex Furniture();

    /// <summary>Whether a thing is part of the building (or a lamp fixed to it) and not something standing in it.</summary>
    public static bool Is(string name)
    {
        // a hash, where the files have no name: nobody knows, so it stays
        if (name.Length == 8 && uint.TryParse(name, NumberStyles.HexNumber, null, out _)) return true;
        name = name.ToLowerInvariant();
        return Words().IsMatch(name) && !Furniture().IsMatch(name);
    }
}
