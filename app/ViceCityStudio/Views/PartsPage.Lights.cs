using System.Numerics;
using GTA6TechStudio.Services;
using HelixToolkit.WinUI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using SDX = SharpDX;

namespace GTA6TechStudio.Views;

/// <summary>The Lights tab: the lamps of the vehicle open here, where each shines from, which way, and its light; and the other things the game puts on a bone: the exhausts' fumes, the number plates, the engine's smoke.</summary>
public sealed partial class PartsPage
{
    private VehicleLamps? _lamps;
    private string? _lampsOf;
    /// <summary>What became of the lamps when a converted car was put on.</summary>
    private string? _lampNote;
    private LampLookPanel? _look;
    private readonly Dictionary<string, Matrix4x4> _ways = new();
    private readonly Dictionary<int, (MeshGeometryModel3D View, (Matrix4x4 Place, SDX.Color4 Colour, bool Selected) Is)> _beams = new();

    private bool OnLights => ViewBar.SelectedItem == LightsItem;

    private const string AllLamps = "All of them";

    /// <summary>The list's groups: parts, or the kinds of lamps this vehicle has.</summary>
    private void FillGroups()
    {
        _syncing = true;
        var was = GroupBox.SelectedItem as string;
        GroupBox.Items.Clear();
        var groups = OnPlates ? Plates.Designs.Select(d => d.Group).Distinct().Prepend(AllPlates).ToArray()
            : OnUpgrades ? _options.Select(o => CarOptions.SlotOf(o.Slot).Name).Distinct().Prepend(AllUpgrades).ToArray()
            : !OnLights ? PartNames.Groups
            : VehicleLamps.Kinds.Where(k => _project?.Parts.Any(p => p.Light && VehicleLamps.KindOf(p.Bone) == k) == true).Select(k => k.Name).Prepend(AllLamps).ToArray();
        foreach (var g in groups) GroupBox.Items.Add(g);
        GroupBox.SelectedItem = groups.Contains(was) ? was : groups[0];
        _syncing = false;
    }

    /// <summary>Shows the page's parts, its tuning options or its lamps.</summary>
    private async Task ShowTabAsync()
    {
        bool on = OnLights;
        if (!on) await SetNightAsync(false);
        LightsButton.Visibility = on ? Visibility.Visible : Visibility.Collapsed;
        if (!OnAnims) ShutAll();
        else FillAnims();
        _selection.RemoveAll(id => _project?[id] is not { } p || (p.Light, p.Option != null) != (on, OnUpgrades) || OnPlates || OnAnims);
        SearchBox.PlaceholderText = on ? "Search lamps and places" : OnPlates ? "Search license plates" : OnUpgrades ? "Search upgrades" : "Search parts";
        UpgradeList.Visibility = OnUpgrades ? Visibility.Visible : Visibility.Collapsed;
        PlateList.Visibility = OnPlates ? Visibility.Visible : Visibility.Collapsed;
        PartList.Visibility = OnUpgrades || OnPlates ? Visibility.Collapsed : Visibility.Visible;
        SizeMode.Visibility = on ? Visibility.Collapsed : Visibility.Visible;
        BeamsMode.Visibility = LampPanel.Visibility = on ? Visibility.Visible : Visibility.Collapsed;
        ResetAllButton.Label = on ? "Reset all of these" : OnPlates ? "Reset the license plate" : OnUpgrades ? "Reset all upgrades" : "Undo all changes";
        if (on && _gizmo.Mode == GizmoMode.Size) SetMode(GizmoMode.Move);
        FillGroups();
        FillRows();
        Sync();
        if (on) await LoadLampsAsync();
        if (OnPlates)
        {
            await LoadPlatesAsync();
            FillPlates();
        }
    }

    /// <summary>Reads what the game hangs on the lamps of the vehicle open here.</summary>
    private async Task LoadLampsAsync()
    {
        if (_vehicle is not { } vehicle || _lampsOf == vehicle.Name) return;
        try
        {
            var lamps = await VehicleLamps.GetAsync(vehicle.Name);
            if (_vehicle != vehicle) return;
            (_lamps, _lampsOf) = (lamps, vehicle.Name);
            _ways.Clear();
            if (OnLights) Sync();
        }
        catch (Exception ex)
        {
            App.Log($"lamps: {vehicle.Name}: {ex}");
            if (OnLights) Result(InfoBarSeverity.Error, "The vehicle's lights could not be read", ex.Message);
        }
    }

    private void ForgetLamps()
    {
        (_lamps, _lampsOf, _lampNote) = (null, null, null);
        _ways.Clear();
    }

    // ---- in the view ----

    /// <summary>A bulb, and an arrow along -z.</summary>
    private static readonly Lazy<Shape> Bulb = new(() =>
    {
        var m = new HelixToolkit.SharpDX.Core.MeshBuilder();
        m.AddSphere(new SDX.Vector3(0, 0, 0), 0.028f, 16, 10);
        m.AddCone(new SDX.Vector3(0, 0, -0.04f), new SDX.Vector3(0, 0, -0.16f), 0.02f, true, 12);
        return Single(m, "light");
    });

    /// <summary>A beam one long and one wide, along -z.</summary>
    private static readonly Lazy<Shape> Cone = new(() =>
    {
        var m = new HelixToolkit.SharpDX.Core.MeshBuilder();
        m.AddCone(new SDX.Vector3(0, 0, -1), new SDX.Vector3(0, 0, 0), 1, false, 40);
        return Single(m, "beam");
    });

    /// <summary>A number plate (30.5 × 15.2 cm) looking along -z, and an arrow out of it.</summary>
    private static readonly Lazy<Shape> PlateShape = new(() =>
    {
        var m = new HelixToolkit.SharpDX.Core.MeshBuilder();
        m.AddBox(new SDX.Vector3(0, 0, 0), 0.305f, 0.152f, 0.006f);
        m.AddCone(new SDX.Vector3(0, 0, -0.01f), new SDX.Vector3(0, 0, -0.09f), 0.015f, true, 12);
        return Single(m, "plate");
    });

    private static bool IsPlace(PartState p) => p.Light && VehicleLamps.KindOf(p.Bone).IsPlace;
    private static bool IsPlate(PartState p) => p.Light && VehicleLamps.KindOf(p.Bone).Id == "plate";

    private static Shape SymbolOf(PartState p) => IsPlate(p) ? PlateShape.Value : Bulb.Value;

    private static Shape Single(HelixToolkit.SharpDX.Core.MeshBuilder m, string name)
    {
        var scene = new ViewScene();
        scene.Materials.Add(new ViewMaterial { Name = name, BaseColor = new SDX.Color4(1f, 0.8f, 0.2f, 1), DoubleSided = true });
        scene.Meshes.Add(new ViewMesh { Name = name, Geometry = m.ToMesh(), MaterialIndex = 0 });
        return MakeShape(scene, scene.Meshes)!;
    }

    /// <summary>The turn that takes -z to the way a lamp shines before it is turned by hand.</summary>
    private Matrix4x4 WayOf(PartState p)
    {
        if (_ways.TryGetValue(p.Bone, out var known)) return known;
        if (IsPlace(p)) return _ways[p.Bone] = PlaceWay(p.Bone);
        var way = p.Fit.M43 < 0 ? -Vector3.UnitZ : Vector3.UnitZ;
        if (_lamps?.Of(p.Bone) is { } lamp && _scene?.Lights.FirstOrDefault(l => l.Bone == p.Bone) is { Place: { Length: 16 } f })
        {
            // along the lamp's own -z; its turn is in the game's axes, the bone's place in the view's
            var v = Vector3.Transform(-Vector3.UnitZ, lamp.Turn);
            var to = Vector3.TransformNormal(new Vector3(v.X, v.Z, -v.Y), PartProject.Matrix(f));
            if (to.Length() > 1e-4f) way = Vector3.Normalize(to);
        }
        var axis = Vector3.Cross(-Vector3.UnitZ, way);
        float along = Vector3.Dot(-Vector3.UnitZ, way);
        return _ways[p.Bone] = axis.Length() < 1e-4f ? along > 0 ? Matrix4x4.Identity : Matrix4x4.CreateRotationY(MathF.PI)
            : Matrix4x4.CreateFromAxisAngle(Vector3.Normalize(axis), MathF.Acos(Math.Clamp(along, -1, 1)));
    }

    /// <summary>
    /// The turn that takes -z to the way the game blows or looks from a bone, with the bone's own up: a plate looks along the bone's y and an
    /// exhaust blows against it (the view's -z and +z), smoke goes up.
    /// </summary>
    private Matrix4x4 PlaceWay(string bone)
    {
        var turn = Matrix4x4.Identity;
        if (_scene?.Lights.FirstOrDefault(l => l.Bone == bone) is { Place: { Length: 16 } f } && Matrix4x4.Decompose(PartProject.Matrix(f), out _, out var q, out _)) turn = Matrix4x4.CreateFromQuaternion(q);
        return VehicleLamps.KindOf(bone).Id switch
        {
            "plate" => turn,
            "exhaust" => Matrix4x4.CreateRotationY(MathF.PI) * turn,
            _ => Matrix4x4.CreateRotationX(MathF.PI / 2)
        };
    }

    /// <summary>What is changed of a lamp's light, by hand or by the parts that light up with it.</summary>
    private LampTune? TuneOf(PartState lamp) => _tunes.GetValueOrDefault(lamp.Bone);
    private Dictionary<string, LampTune> _tunes = new();

    private SDX.Color4 ColourOf(PartState p)
    {
        if (IsPlace(p)) return VehicleLamps.KindOf(p.Bone).Id switch { "plate" => new(0.85f, 0.87f, 0.9f, 1), "exhaust" => new(1f, 0.45f, 0.1f, 1), _ => new(0.55f, 0.6f, 0.65f, 1) };
        var c = TuneOf(p)?.Colour is { } hex ? LampTune.Parts(hex) : _lamps?.Of(p.Bone)?.Light.Colour.Select(v => (float)v / 255).ToArray() ?? new[] { 1f, 0.8f, 0.4f };
        return new SDX.Color4(c[0], c[1], c[2], 1);
    }

    private static PhongMaterial Glow(SDX.Color4 c, bool selected, float alpha = 1) => new()
    {
        DiffuseColor = new SDX.Color4(c.Red * 0.2f, c.Green * 0.2f, c.Blue * 0.2f, alpha), AmbientColor = new SDX.Color4(0, 0, 0, 1), SpecularColor = new SDX.Color4(0, 0, 0, 1),
        EmissiveColor = selected ? new SDX.Color4(0.25f, 0.75f, 1f, 1) : new SDX.Color4(c.Red, c.Green, c.Blue, 1)
    };

    /// <summary>The beams of the selected lamps, or of all: as wide as the light ends, and longer the further it reaches (not to scale: a headlight's is 40 m).</summary>
    private void SyncBeams()
    {
        if (_viewport is not { } viewport) return;
        var now = _night || !OnLights || _project == null ? new List<PartState>()
            : _project.Parts.Where(p => p is { Light: true, Hidden: false } && (BeamsMode.IsChecked == true || _selection.Contains(p.Id)) && _lamps?.Of(p.Bone) != null).ToList();
        foreach (var id in _beams.Keys.Except(now.Select(p => p.Id)).ToList())
        {
            viewport.Items.Remove(_beams[id].View);
            _beams.Remove(id);
        }
        foreach (var p in now)
        {
            var light = _lamps!.Of(p.Bone)!.Light;
            var tune = TuneOf(p) ?? LampTune.Stock;
            float length = light.Power * tune.Power <= 0 ? 0.001f : 0.5f * MathF.Sqrt((float)(light.Reach * tune.Reach));
            float angle = (float)Math.Min(light.Outer * tune.Width, 80) * MathF.PI / 180, across = length * MathF.Sin(angle);
            var is_ = (Place: Matrix4x4.CreateScale(across, across, length * MathF.Cos(angle)) * Place(p), Colour: ColourOf(p), Selected: _selection.Contains(p.Id));
            bool had = _beams.TryGetValue(p.Id, out var b);
            if (had && b.Is == is_) continue;
            var view = had ? b.View : new MeshGeometryModel3D { Geometry = Cone.Value.Meshes[0].Geometry, CullMode = SDX.Direct3D11.CullMode.None, IsTransparent = true, IsHitTestVisible = false };
            view.HxTransform3D = X(is_.Place);
            if (!had || b.Is.Colour != is_.Colour || b.Is.Selected != is_.Selected) view.Material = Glow(is_.Colour, false, is_.Selected ? 0.28f : 0.14f);
            if (!had) viewport.Items.Add(view);
            _beams[p.Id] = (view, is_);
        }
    }

    private void Beams_Click(object sender, RoutedEventArgs e) => SyncBeams();

    /// <summary>The lamp under the pointer, by its bulb on the screen; clicking again goes on to the next one in the same place.</summary>
    private int LampAt(Vector2 at)
    {
        var near = _project!.Parts.Where(p => p.Light && InView(p)).Select(p => (p.Id, Off: _orbit.Project(Pivot(p) + p.Pose.Move) is { } s ? Vector2.Distance(s, at) : float.MaxValue))
            .Where(h => h.Off < 18).OrderBy(h => MathF.Round(h.Off / 4)).ThenBy(h => h.Id).Select(h => h.Id).ToList();
        if (near.Count == 0) return 0;
        int now = _selection.Count == 1 ? near.IndexOf(_selection[0]) : -1;
        return near[(now + 1) % near.Count];
    }

    /// <summary>The lamp whose glass is under the pointer, when that is the first thing there.</summary>
    private int LampThrough(Vector2 at)
    {
        var ray = _orbit.Ray(at);
        var hits = _project!.Parts.Where(p => !p.Light && InView(p) && ShapeOf(p) != null).Select(p => (Part: p, Far: ShapeOf(p)!.Meshes.Min(m => Picking.Hit(ray, m.Geometry, Shown(p)))))
            .Where(h => h.Far != null).OrderBy(h => h.Far).ToList();
        // a cover, a frame or a reflector may lie a little before it
        return hits.TakeWhile(h => h.Far < hits[0].Far + 0.1f).Select(h => _project.LampOn(_project.CircuitOf(h.Part))).FirstOrDefault(l => l != null && !IsPlace(l))?.Id ?? 0;
    }

    // ---- editing ----

    /// <summary>The lamps on the other side of these, when both sides go together.</summary>
    private List<(PartState Of, PartState Other)> OtherSides(IEnumerable<PartState> lamps)
    {
        if (!OnLights || BothSides.IsChecked != true || _project == null) return new();
        var list = lamps.Where(p => p.Light).ToList();
        return list.Select(p => (Of: p, Other: OtherLamp(p))).Where(x => x.Other != null && list.All(p => p.Id != x.Other.Id)).Select(x => (x.Of, x.Other!)).ToList();
    }

    private PartState? OtherLamp(PartState p)
    {
        if (!IsPlace(p)) return PartNames.OtherSide(p.Bone) is { } name ? _project!.Parts.FirstOrDefault(x => x.Light && x.Bone == name) : null;
        // an exhaust's name doesn't tell its side: the one across from it is the one that is there
        var at = Pivot(p) + p.Pose.Move;
        if (MathF.Abs(at.X) < 0.04f) return null;
        return _project!.Parts.Where(x => x.Light && x.Id != p.Id && x.Hidden == p.Hidden && VehicleLamps.KindOf(x.Bone) == VehicleLamps.KindOf(p.Bone))
            .Select(x => (Of: x, Off: Vector3.Distance(Pivot(x) + x.Pose.Move, at * new Vector3(-1, 1, 1)))).Where(x => x.Off < 0.04f).OrderBy(x => x.Off).Select(x => x.Of).FirstOrDefault();
    }

    /// <summary>The lights that go with a number plate: those at its end of the car.</summary>
    private IEnumerable<int> PlateLights(PartState plate) =>
        _project!.Parts.Where(x => x.Light && VehicleLamps.KindOf(x.Bone).Id == "platelight" && (x.Fit.M43 < 0) == (plate.Fit.M43 < 0)).Select(x => x.Id);

    /// <summary>How <paramref name="other"/> shines as <paramref name="p"/> does, seen in a mirror.</summary>
    private PartPose MirroredPose(PartState p, PartState other)
    {
        var at = Pivot(p) + p.Pose.Move;
        return new PartPose { Move = new Vector3(-at.X, at.Y, at.Z) - Pivot(other), Turn = MirrorTurn(p.Pose.Turn) };
    }

    private void ChangeLamps(Func<PartState, PartState> change, string key = "")
    {
        var lamps = Selected.Where(p => p.Light).ToList();
        Change(lamps.Concat(OtherSides(lamps).Select(o => o.Other)).Select(p => p.Id).ToList(), change, key);
    }

    private void Look_Changed(Func<LampTune, LampTune> change, string key) => ChangeLamps(p =>
    {
        var tune = change(p.Tune ?? LampTune.Stock);
        return p with { Tune = tune.IsStock ? null : tune };
    }, key.Length == 0 ? "" : $"lamps {string.Join(",", _selection)} {key}");

    private void SameKind_Click(object sender, RoutedEventArgs e)
    {
        if (Primary is not { } p) return;
        var kind = VehicleLamps.KindOf(p.Bone);
        _selection.Clear();
        _selection.AddRange(_project!.Parts.Where(x => x.Light && x.Id != p.Id && VehicleLamps.KindOf(x.Bone) == kind).Select(x => x.Id).Append(p.Id));
        _project.Seal();
        Sync();
    }

    /// <summary>The lamp part of the panel.</summary>
    private void ShowLamp(PartState p)
    {
        var kind = VehicleLamps.KindOf(p.Bone);
        int same = _project!.Parts.Count(x => x.Light && VehicleLamps.KindOf(x.Bone) == kind);
        SameKind.Visibility = same > _selection.Count ? Visibility.Visible : Visibility.Collapsed;
        SameKind.Content = $"Select all {same}";
        BothSides.Visibility = Selected.Any(x => x.Light && OtherLamp(x) != null) ? Visibility.Visible : Visibility.Collapsed;
        ToolTipService.SetToolTip(SameKind, kind.Name);
        var light = p.Hidden ? null : _lamps?.Of(p.Bone)?.Light;
        if (_look == null && light != null)
        {
            _look = new LampLookPanel();
            _look.Changed += Look_Changed;
            LampPanel.Children.Add(_look);
        }
        if (_look != null) _look.Visibility = light != null ? Visibility.Visible : Visibility.Collapsed;
        if (light != null) _look!.Show(p.Tune ?? LampTune.Stock, light);
        LampText.Text = kind.IsPlace ? (kind.Id, p.Hidden) switch
            {
                ("exhaust", false) => "Fumes and backfire come out here, the way the arrow points.",
                ("exhaust", true) => "Off: nothing comes out here.",
                ("plate", false) => "The license plate sits here and looks the way the arrow points.",
                ("plate", true) => "Off: the car has no license plate here.",
                ("engine", false) => "The engine is heard from here.",
                ("engine", true) => "Off: the engine isn't heard from here.",
                (_, false) => "The engine smokes from here when it is broken.",
                _ => "Off: no smoke comes from here."
            }
            : p.Hidden ? "Off: the game finds no lamp here."
            : _lamps == null ? "Reading the game's lights…"
            : light == null ? "The game hangs no light on this one, unless a tuning part does."
            : _lamps.Also.Count > 0 ? $"Colour and beam also change on: {string.Join(", ", _lamps.Also)}" : "";
        LampText.Visibility = LampText.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    // ---- a converted car's ----

    /// <summary>
    /// What becomes of the vehicle's lamps under a converted car: each goes where the model's own light of its kind is, in its colour; one the model
    /// has nothing for is switched off. A model without lights of its own has the middle of its lamps' glass.
    /// </summary>
    private async Task<Dictionary<string, LampHome>> LightsForAsync(IReadOnlyList<PartState> car, IReadOnlyList<SplitLight> own)
    {
        var lamps = _project!.Parts.Where(p => p.Light && !IsPlace(p)).Select(p => new LampFitting.Lamp(p.Bone, p.Fit.Translation)).ToList();
        var isPlace = VehicleLamps.Kinds.Where(k => k.IsPlace).Select(k => k.Id).ToHashSet();
        var places = PlacesFor(car, own.Where(l => isPlace.Contains(l.Kind)).ToList());
        own = own.Where(l => !isPlace.Contains(l.Kind)).ToList();
        var fit = LampFitting.Fit(lamps, own.Select(l => Raised(car, l)).ToList(), GlassOf(car, lamps));
        _lampNote = _placeNote;
        if (fit.Count == 0) return places;
        await LoadLampsAsync();
        LampTune? Colour(string bone, float[]? c)
        {
            if (c is not { Length: 3 } || _lamps?.Of(bone)?.Light.Colour is not { Length: 3 } game || game.Max() is var most && most <= 0) return null;
            // the game's own where it is about the same
            return Enumerable.Range(0, 3).Max(i => Math.Abs(c[i] - game[i] / most)) > 0.25 ? new LampTune(LampTune.Hex(c[0], c[1], c[2])) : null;
        }
        var at = lamps.ToDictionary(l => l.Bone, l => l.At);
        var homes = fit.ToDictionary(f => f.Key, f => f.Value.Off ? new LampHome(PartPose.None, true, null)
            : new LampHome(new PartPose { Move = f.Value.At - at[f.Key] }, false, Colour(f.Key, f.Value.Colour)));
        foreach (var (bone, home) in places) homes[bone] = home;

        int from = fit.Count(f => f.Value is { Off: false, Own: true }), off = fit.Count(f => f.Value.Off);
        var none = own.Select(l => l.Kind).Distinct().Where(k => k is not ("marker" or "highbeam" or "platelight") && lamps.All(l => VehicleLamps.KindOf(l.Bone).Id != k))
            .Select(k => VehicleLamps.NameOf(k).ToLowerInvariant()).ToList();
        var said = new List<string> { from > 0 ? $"{from} lamps shine from the model's own lights." : "The model has no lights of its own: the lamps shine from its lamp glass." };
        if (off > 0) said.Add($"{off} of {_vehicle!.Title}'s lamps that the model hasn't got are off.");
        if (none.Count > 0) said.Add($"{_vehicle!.Title} has no lamps for the model's {PartNames.List(none)}{(none.Contains(VehicleLamps.NameOf("extra").ToLowerInvariant()) ? ": an ambulance has ones that flash" : "")}.");
        if (_placeNote != null) said.Add(_placeNote);
        _lampNote = string.Join(" ", said);
        App.Log($"parts: lights: {_lampNote}");
        return homes;
    }

    private string? _placeNote;

    /// <summary>The vehicle's exhausts, number plates and engine smoke where the converted car has its own.</summary>
    private Dictionary<string, LampHome> PlacesFor(IReadOnlyList<PartState> car, List<SplitLight> own)
    {
        _placeNote = null;
        var spots = _project!.Parts.Where(IsPlace).Select(p => new LampFitting.Spot(p.Bone, p.Fit.Translation, Vector3.TransformNormal(-Vector3.UnitZ, WayOf(p)))).ToList();
        if (own.All(l => l.Kind != "plate"))
            // the model doesn't tell: it goes on the body, at the height the vehicle has it
            foreach (var plate in spots.Where(s => VehicleLamps.KindOf(s.Bone).Id == "plate"))
                if (SkinAt(car, plate.At) is { } z) own.Add(new("plate", new[] { plate.At.X, plate.At.Y, z }, Array.Empty<float>(), null, 1));
        var fit = LampFitting.Places(spots, own);
        var at = spots.ToDictionary(s => s.Bone, s => s.At);
        var homes = fit.ToDictionary(f => f.Key, f => f.Value.Off ? new LampHome(PartPose.None, true, null) : new LampHome(new PartPose { Move = f.Value.At - at[f.Key], Turn = f.Value.Turn }, false, null));
        // a plate's light stays over the plate
        foreach (var plate in _project.Parts.Where(p => IsPlate(p) && homes.TryGetValue(p.Bone, out var h) && !h.Hidden))
            foreach (var light in PlateLights(plate).Select(id => _project[id]!))
                homes[light.Bone] = new LampHome(PartPose.None.Follow(PartPose.None, homes[plate.Bone].Pose, Pivot(plate), Pivot(light)), false, null);

        int Count(string kind, bool off) => fit.Count(f => VehicleLamps.KindOf(f.Key).Id == kind && f.Value.Off == off);
        var said = new List<string>();
        if (Count("exhaust", false) is > 0 and var pipes) said.Add(pipes == 1 ? "The fumes come out of the model's own exhaust." : $"The fumes come out of {pipes} of the model's own exhausts.");
        if (Count("plate", false) > 0) said.Add(Count("plate", true) > 0 ? "It has a license plate at the back only, as the model does." : "The license plate sits where the model has one.");
        if (said.Count > 0) _placeNote = string.Join(" ", said);
        return homes;
    }

    /// <summary>How far out the body is at a height, in the middle of the car, at the end of it <paramref name="at"/> is near.</summary>
    private float? SkinAt(IEnumerable<PartState> car, Vector3 at)
    {
        float end = at.Z < 0 ? -1 : 1, most = float.MinValue;
        foreach (var p in car.Where(p => ShapeOf(p) != null))
        {
            var place = Place(p);
            foreach (var g in ShapeOf(p)!.Meshes.Select(m => m.Geometry))
            {
                var v = g.Positions.Select(q => Vector3.Transform(new Vector3(q.X, q.Y, q.Z), place)).ToArray();
                for (int i = 0; i + 2 < g.Indices.Count; i += 3)
                {
                    Vector3 a = v[g.Indices[i]], b = v[g.Indices[i + 1]], c = v[g.Indices[i + 2]];
                    if (MathF.Max(a.Z * end, MathF.Max(b.Z * end, c.Z * end)) <= MathF.Max(most, 0.5f) || MathF.Min(a.X, MathF.Min(b.X, c.X)) > at.X + 0.15f || MathF.Max(a.X, MathF.Max(b.X, c.X)) < at.X - 0.15f
                        || MathF.Min(a.Y, MathF.Min(b.Y, c.Y)) > at.Y + 0.07f || MathF.Max(a.Y, MathF.Max(b.Y, c.Y)) < at.Y - 0.07f) continue;
                    // the points of it that are behind the plate
                    for (int s = 0; s <= 8; s++)
                        for (int t = 0; t <= 8 - s; t++)
                        {
                            var q = a + (b - a) * (s / 8f) + (c - a) * (t / 8f);
                            if (MathF.Abs(q.X - at.X) <= 0.15f && MathF.Abs(q.Y - at.Y) <= 0.07f) most = MathF.Max(most, q.Z * end);
                        }
                }
            }
        }
        return most > 0.5f ? (most + 0.006f) * end : null;
    }

    /// <summary>Every point of the parts that is within <paramref name="reach"/> of a place, looked at from above.</summary>
    private IEnumerable<Vector3> PointsOver(IEnumerable<PartState> parts, Vector3 at, float reach) => parts.Where(p => ShapeOf(p) != null).SelectMany(p =>
    {
        var place = Place(p);
        return ShapeOf(p)!.Meshes.SelectMany(m => m.Geometry.Positions).Select(v => Vector3.Transform(new Vector3(v.X, v.Y, v.Z), place));
    }).Where(v => MathF.Abs(v.X - at.X) < reach && MathF.Abs(v.Z - at.Z) < reach);

    /// <summary>A headlight that is folded away looks down; it shines from over its cover then, or the body would stand in its way.</summary>
    private SplitLight Raised(IReadOnlyList<PartState> car, SplitLight l)
    {
        if (l.Kind is not ("headlight" or "highbeam") || l.To.Length != 3 || l.To[2] < -0.8f || l.To[1] > -0.4f) return l;
        var top = PointsOver(car, l.Place, 0.1f).Select(v => v.Y).DefaultIfEmpty(l.At[1]).Max();
        return top - l.At[1] is > 0 and < 0.35f ? l with { At = new[] { l.At[0], top + 0.03f, l.At[2] } } : l;
    }

    /// <summary>The middle of the glass that lights up with each lamp, just behind it.</summary>
    private Dictionary<string, Vector3> GlassOf(IReadOnlyList<PartState> car, IReadOnlyList<LampFitting.Lamp> lamps)
    {
        var glass = new Dictionary<string, Vector3>();
        foreach (var lamp in car.Where(p => p.Finish?.StartsWith(LampFinish) == true).GroupBy(LampBoneOf))
        {
            if (lamps.FirstOrDefault(l => l.Bone == lamp.Key) is not { } light) continue;
            var points = PointsOver(lamp, Vector3.Zero, float.MaxValue).ToList();
            if (points.Count == 0) continue;
            // the middle of most of it: a high brake light on the same bone doesn't pull it away from the lamp
            static float Middle(IEnumerable<float> v) { var s = v.Order().ToList(); return s[s.Count / 2]; }
            var at = new Vector3(Middle(points.Select(p => p.X)), Middle(points.Select(p => p.Y)), 0);
            // just behind the glass there, so that the body doesn't stand in the light's way (the car's front is at -z)
            var deep = points.Where(p => MathF.Abs(p.X - at.X) < 0.15f && MathF.Abs(p.Y - at.Y) < 0.15f).Select(p => p.Z).DefaultIfEmpty(Middle(points.Select(p => p.Z))).ToList();
            at.Z = light.At.Z < 0 ? deep.Min() + (deep.Max() - deep.Min()) / 4 : deep.Max() - (deep.Max() - deep.Min()) / 4;
            glass[light.Bone] = at;
        }
        return glass;
    }

#if DEBUG
    internal async Task<string> TestLampsAsync(string[] a)
    {
        PartState Lamp(string bone) => _project!.Parts.First(p => p.Light && p.Bone == bone);
        string Say(PartState p) => $"{p.Bone} {(p.Hidden ? "off" : $"at {Pivot(p) + p.Pose.Move:0.00} turn {p.Pose.Degrees:0} {p.Tune?.ToString() ?? "stock"}")}{(p.IsEdited ? " edited" : "")}";
        switch (a[1])
        {
            case "on":
                ViewBar.SelectedItem = LightsItem;
                for (int i = 0; i < 300 && _lamps == null; i++) await Task.Delay(100);
                break;
            case "off": ViewBar.SelectedItem = PartsItem; break;
            case "all":
                return string.Join("\n", _project!.Parts.Where(p => p.Light).Select(p => $"{Say(p)} {(_lamps?.Of(p.Bone)?.Light is { } l
                    ? $"[{string.Join(",", l.Colour)} power {l.Power} reach {l.Reach} {l.Inner}-{l.Outer}] way {Vector3.TransformNormal(-Vector3.UnitZ, WayOf(p)):0.0}" : "no light")}")) + $"\n{_lampNote}";
            case "pick": Select(Lamp(a[2]).Id, a.Length > 3); break;
            case "kind": SameKind_Click(this, null!); break;
            case "both": BothSides.IsChecked = a[2] == "on"; break;
            case "beams": BeamsMode.IsChecked = a[2] == "on"; SyncBeams(); break;
            case "look": _look!.Test(a[2], a[3]); break;
            // night | on or off; press | high, fog, brake, turn or reverse
            case "night": await SetNightAsync(a[2] == "on"); for (int i = 0; i < 200 && _night && (_nightBusy || _nightOf.Length == 0); i++) await Task.Delay(50); break;
            case "press":
            {
                var button = a[2] switch { "high" => NightHigh, "fog" => NightFog, "brake" => NightBrake, "turn" => NightTurn, _ => NightReverse };
                button.IsChecked = button.IsChecked != true;
                Night_Click(button, null!);
                for (int i = 0; i < 100 && (i < 4 || _nightBusy); i++) await Task.Delay(50);
                break;
            }
            // from | yaw|pitch|half the width of what is looked at|metres ahead of the car's middle
            case "from":
            {
                float N(int i) => float.Parse(a[i], System.Globalization.CultureInfo.InvariantCulture);
                _orbit.TestLook(new SDX.BoundingBox(new SDX.Vector3(-N(4), -0.5f, -N(4) - N(5)), new SDX.Vector3(N(4), 0.5f, N(4) - N(5))), N(2), 1, N(3));
                break;
            }
            case "solo": NightSolo.IsChecked = a[2] == "on"; Night_Click(NightSolo, null!); await Task.Delay(1500); break;
            case "through": { var v = a[2].Split(',').Select(x => float.Parse(x, System.Globalization.CultureInfo.InvariantCulture)).ToArray(); Viewport_Clicked(_orbit.Project(new Vector3(v[0], v[1], v[2]))!.Value, false); break; }
            case "switch": RemoveSelected(); break;
            case "reset": Reset_Click(this, null!); break;
            case "reset-all": ResetAll_Click(this, null!); break;
            case "frame": FrameSelected(); break;
            case "click": Viewport_Clicked(_orbit.Project(Pivot(Lamp(a[2])) + Lamp(a[2]).Pose.Move)!.Value, false); break;
        }
        await Task.Delay(300);
        return $"{(OnLights ? "lights" : "parts")}: {string.Join("; ", Selected.Select(Say))} | {LampText.Text} | {_beams.Count} beams, {_rows.Count} rows, undo {_project?.CanUndo}";
    }
#endif
}
