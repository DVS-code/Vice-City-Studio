using System.Numerics;
using System.Runtime.InteropServices;
using SharpDX.Direct3D;
using SharpDX.Direct3D11;
using SharpDX.DXGI;
using SharpDX.Mathematics.Interop;

namespace GTA6TechStudio.Services.World;

/// <summary>Small pictures of single models, drawn beside the view (see <see cref="ModelPictures"/>).</summary>
public sealed unsafe partial class WorldRenderer
{
    /// <summary>A picture's side in pixels.</summary>
    public const int PictureSide = 224;

    private Stage? _pictureStage;
    private Sheet? _pictureWhole;

    /// <summary>
    /// Draws a model by itself, from a little above, as large as it fits. The picture comes when the graphics card is done
    /// with it: see <see cref="PictureRead"/>. On the page's thread, as all drawing.
    /// </summary>
    public Texture2D Picture(WorldModel model)
    {
        _pictureStage ??= new Stage(Device, PictureSide, PictureSide, 4, false);
        _pictureWhole ??= new Sheet(Device, PictureSide, PictureSide, Format.B8G8R8A8_UNorm);
        var (lo, hi) = model.Box;
        var middle = (lo + hi) / 2;
        // made one size, so that a napkin isn't nearer than the camera draws
        float size = 1 / MathF.Max((hi - lo).Length() / 2, 1e-5f);
        var place = Matrix4x4.CreateTranslation(-middle) * Matrix4x4.CreateScale(size);
        var camera = new FlyCamera { Yaw = -0.6f, Pitch = -0.35f };
        float away = 0;
        for (int i = 0; i < 8; i++)
        {
            var corner = Vector3.Transform(new Vector3((i & 1) != 0 ? hi.X : lo.X, (i & 2) != 0 ? hi.Y : lo.Y, (i & 4) != 0 ? hi.Z : lo.Z), place);
            float beside = MathF.Max(MathF.Abs(Vector3.Dot(corner, camera.Right)), MathF.Abs(Vector3.Dot(corner, camera.Up)));
            away = MathF.Max(away, beside / (FlyCamera.TanHalf * 0.92f) - Vector3.Dot(corner, camera.Forward));
        }
        camera.LookAt(Vector3.Zero, away);

        var view = camera.RelativeView * FlyCamera.Projection(1);
        Matrix4x4.Invert(view, out var toEye);
        var light = SkyLight.At(14);
        // lit from the camera's side
        var f = new FrameData
        {
            View = view, Eye = camera.Position, Pixel = new Vector2(2f / PictureSide), PerPixel = 2 * FlyCamera.TanHalf / PictureSide, Back = toEye,
            Sun = Vector3.Normalize(new Vector3(0.1f, 0.8f, 0.6f)), SunLight = light.SunLight, Exposure = light.Exposure, Zenith = light.Zenith, Lamps = 1,
            Horizon = light.Horizon, SkyFill = light.SkyFill, GroundFill = light.GroundFill
        };
        _gpu.UpdateSubresource(ref f, _frame);
        _pictureStage.Start(_gpu);
        Set();

        Room(ref _places, ref _placesRoom, 1, 64);
        var box = _gpu.MapSubresource(_places, 0, MapMode.WriteDiscard, SharpDX.Direct3D11.MapFlags.None);
        *(Matrix4x4*)box.DataPointer = place;
        _gpu.UnmapSubresource(_places, 0);
        model.First = 0;
        model.Places.Clear();
        model.Places.Add(place);
        var one = new[] { model };
        int calls = Calls;
        Use("ModelV", Pixel(WorldShaders.Source, "ModelP", 4));
        States(_off, _writes, _solid);
        Models(one, PartKind.Opaque);
        States(_leaves, _writes, _solid);
        Models(one, PartKind.Cut);
        States(_laid, _reads, _pushed);
        Models(one, PartKind.Laid);
        States(_glass, _reads, _solid);
        Models(one, PartKind.Glass);
        Calls = calls;
        model.Places.Clear();

        Whole(Pixel(WorldShaders.Finish, "JoinP", 4), new[] { _pictureStage.Moved.Into }, PictureSide, PictureSide, default,
            new[] { (0, _pictureStage.Light.View), (1, _pictureStage.More.View), (2, (ShaderResourceView?)_pictureStage.Deep) });
        Whole("ShowP", _pictureWhole, new() { Plain = new Vector4(0.155f, 0.17f, 0.195f, 1) }, (6, _pictureStage.Moved.View), (7, _pictureStage.Moved.View), (9, _plain[4]), (10, _plain[4]));
        var d = _pictureWhole.Texture.Description;
        (d.Usage, d.BindFlags, d.CpuAccessFlags) = (ResourceUsage.Staging, BindFlags.None, CpuAccessFlags.Read);
        var copy = new Texture2D(Device, d);
        _gpu.CopyResource(_pictureWhole.Texture, copy);
        _gpu.OutputMerger.ResetTargets();
        _gpu.Flush();
        return copy;
    }

    /// <summary>The pixels (blue, green, red, and one that says nothing) of a picture, or null while the graphics card is still at it.</summary>
    public byte[]? PictureRead(Texture2D copy)
    {
        var box = _gpu.MapSubresource(copy, 0, MapMode.Read, SharpDX.Direct3D11.MapFlags.DoNotWait);
        if (box.DataPointer == IntPtr.Zero) return null;
        var pixels = new byte[PictureSide * PictureSide * 4];
        for (int y = 0; y < PictureSide; y++) Marshal.Copy(box.DataPointer + y * box.RowPitch, pixels, y * PictureSide * 4, PictureSide * 4);
        _gpu.UnmapSubresource(copy, 0);
        return pixels;
    }
}
