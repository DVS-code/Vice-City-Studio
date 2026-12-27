using System.Numerics;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml.Controls;

namespace GTA6TechStudio.Views;

/// <summary>
/// What a converted car would be without in the game and its maker may not expect: a hood or a bumper that is only among its upgrades, and lamps
/// that are switched off, and a hood or doors that nothing of the model opens with. Said when the car has been converted, saved or installed, with a button that puts it right.
/// </summary>
public sealed partial class PartsPage
{
    private sealed record Finding(string Title, string Text, string? Fix = null, Func<Task>? Do = null);

    /// <summary>The first thing to say about the car as it is, or null when nothing is the matter.</summary>
    private async Task<Finding?> CheckAsync()
    {
        if (_project is not { IsConverted: true } project) return null;
        var lacks = await LacksAsync(project);
        if (lacks.Count > 0)
        {
            var kinds = PartNames.List(lacks.Select(l => CarOptions.KindName(l.Kind).ToLowerInvariant()).ToList());
            var them = lacks.Count == 1 ? "it" : "them";
            var put = PartNames.List(lacks.Select(l => NameOfWorn(KeyOfOption(l.Option))).ToList());
            return new($"The car has no {kinds} of its own",
                $"The {kinds} {(lacks.Count == 1 ? "is" : "are")} only among its upgrades, so the car drives around without {them} until a tuning shop fits {(lacks.Count == 1 ? "one" : "them")}. This puts on: {put}.",
                $"Put {them} on the car", () => PutOnAsync(lacks));
        }
        var off = project.SwitchedOff();
        if (off.Count > 0)
        {
            var lamps = PartNames.List(off.Select(p => p.Label.ToLowerInvariant()).ToList());
            return new("Some lights are switched off", $"These stay dark in the game: {lamps}. They can be switched on and off on the Lights and places tab.",
                off.Count == 1 ? "Switch it on" : "Switch them on", async () =>
                {
                    project.Change(off.Select(p => p.Id).ToList(), p => p with { Hidden = false });
                    Edited();
                    await CheckedAsync(InfoBarSeverity.Success, "Switched on", $"Now on: {lamps}. Save the mod to keep it so.");
                });
        }
        if (project.Shut() is { Count: > 0 } shut)
        {
            var lids = PartNames.List(shut.Select(l => (l is "bonnet" or "boot" ? LidName(l) : PartNames.Friendly(l)).ToLowerInvariant()).ToList());
            return new($"Not everything opens", $"The model has no parts of its own for these, so they stay shut in the game: {lids}.");
        }
        return null;
    }

    /// <summary>The hood and bumpers that are only upgrades and whose place on the car is empty.</summary>
    private async Task<IReadOnlyList<(string Kind, string Option)>> LacksAsync(PartProject project)
    {
        var lacks = project.Lacks();
        if (lacks.Count == 0) return lacks;
        try
        {
            var mine = lacks.Select(l => (l, Parts: project.Parts.Where(p => !p.IsStock && !p.Hidden && p.Option == l.Option && p.Unit == l.Kind).ToList())).ToList();
            foreach (var p in mine.SelectMany(m => m.Parts)) await ReadShapeAsync(p);
            List<Vector3[]> Corners(IEnumerable<PartState> parts) => parts.Where(p => ShapeOf(p) != null).SelectMany(p =>
            {
                var place = Place(p);
                return ShapeOf(p)!.Meshes.Select(m =>
                {
                    var v = m.Geometry.Positions.Select(q => Vector3.Transform(new Vector3(q.X, q.Y, q.Z), place)).ToArray();
                    return m.Geometry.Indices.Select(i => v[i]).ToArray();
                });
            }).ToList();
            return await Task.Run(() =>
            {
                var car = Corners(project.Parts.Where(p => p.OnCar && !p.Hidden));
                return mine.Where(m => !Silhouette.Covered(m.l.Kind, Corners(m.Parts), car)).Select(m => m.l).ToList();
            });
        }
        catch (Exception ex)
        {
            App.Log($"parts: check: {ex}");   // a check is no reason to stop what was asked for
            return Array.Empty<(string, string)>();
        }
    }

    private string KeyOfOption(string option) => OptionOf(option)?.Key ?? option;

    /// <summary>Puts upgrades on the car for good: the options they were in become the game's own again.</summary>
    private async Task PutOnAsync(IReadOnlyList<(string Kind, string Option)> lacks)
    {
        if (_project is not { } project || _busy || _working) return;
        var names = PartNames.List(lacks.Select(l => NameOfWorn(KeyOfOption(l.Option))).ToList());
        foreach (var (_, option) in lacks)
        {
            foreach (var slot in _worn.Where(w => w.Value == KeyOfOption(option)).Select(w => w.Key).ToList()) _worn.Remove(slot);
            project.Swap(option, BodyBone());
        }
        (_upgrade, _slot) = (null, null);
        _selection.Clear();
        FillBones();
        Edited();
        await CheckedAsync(InfoBarSeverity.Success, "On the car now", $"{names}. Save the mod to keep it so.");
    }

    /// <summary>Says how something went, and with it what <see cref="CheckAsync"/> finds.</summary>
    private async Task CheckedAsync(InfoBarSeverity severity, string title, string message = "")
    {
        if (await CheckAsync() is not { } found)
        {
            Result(severity, title, message);
            return;
        }
        Result(InfoBarSeverity.Warning, $"{title}. {found.Title}", message.Length > 0 ? $"{found.Text}\n{message}" : found.Text);
        if (found.Do is not { } fix) return;
        var button = new Button { Content = found.Fix };
        button.Click += async (_, _) => await fix();
        ResultBar.ActionButton = button;
    }

#if DEBUG
    /// <summary>check, or check | fix: what the message says, and presses its button.</summary>
    internal async Task<string> TestCheckAsync(bool fix)
    {
        if (!fix) await CheckedAsync(InfoBarSeverity.Informational, "Checked");
        else if (await CheckAsync() is { Do: { } fix2 }) await fix2();
        return $"{ResultBar.Severity}: {ResultBar.Title} | {ResultBar.Message} | {(ResultBar.ActionButton as Button)?.Content ?? "-"}";
    }
#endif
}
