namespace GTA6TechStudio.Services;

/// <summary>What a dyno run needs to know of the car: the tune's numbers, as the handling has them.</summary>
/// <param name="Curve">the torque's share of the peak over the engine's speed</param>
/// <param name="Peak">N·m</param>
/// <param name="Ratios">the forward gears, first gear first</param>
/// <param name="Tyre">the tyres' radius, in metres</param>
/// <param name="Load">the rollers' weight as the car feels it, in kg (<see cref="DynoCar.LoadFor"/>)</param>
public sealed record DynoCar(IReadOnlyList<TorquePoint> Curve, float Peak, float FinalDrive, IReadOnlyList<float> Ratios, float Tyre, float Load)
{
    public float From => DynoCurves.Range(Curve).From;
    /// <summary>Where the curve ends: the pull's end.</summary>
    public float Redline => DynoCurves.Range(Curve).To;
    public float Idle => Math.Clamp(Redline * 0.13f, 550, 1000);
    /// <summary>Where a pull starts.</summary>
    public float PullFrom => Math.Max(From + (Redline - From) * 0.1f, Idle * 1.15f);
    public float Torque(float rpm) => Peak * DynoCurves.Fraction(Curve, rpm);
    public float Inertia => 0.06f + Peak * 0.0004f;
    /// <summary>The engine's own drag: what slows it with the throttle closed.</summary>
    public float Drag(float rpm) => Peak * (0.07f + 0.10f * rpm / Math.Max(Redline, 1));
    /// <summary>Turns of the engine a metre of the rollers.</summary>
    public float Gearing(int gear) => Ratios[gear] * FinalDrive / Tyre;
    public float RpmAt(float speed, int gear) => speed * Gearing(gear) * 60 / (2 * MathF.PI);

    /// <summary>The gear a dyno pulls in: the one nearest to straight through (1:1).</summary>
    public static int PullGear(IReadOnlyList<float> ratios) =>
        Enumerable.Range(0, ratios.Count).OrderBy(i => MathF.Abs(MathF.Log(Math.Max(ratios[i], 0.01f)))).First();

    /// <summary>How long a pull in <paramref name="gear"/> takes, in seconds.</summary>
    public float PullTime(int gear)
    {
        float time = 0, k = Gearing(gear), mass = Load + Inertia * k * k, step = (Redline - PullFrom) / 200;
        for (float rpm = PullFrom; rpm < Redline; rpm += step)
            time += step * 2 * MathF.PI / 60 / k * mass / Math.Max(Torque(rpm) * k, 1);
        return time;
    }

    /// <summary>The rollers' load that gives the car, as the game has it, a pull of 7 to 10 seconds. A tune then pulls faster or slower on the same load.</summary>
    public static float LoadFor(DynoCar stock)
    {
        var car = stock with { Load = 450 };
        int gear = PullGear(car.Ratios);
        float time = car.PullTime(gear);
        return 450 * Math.Clamp(time, 7, 10) / Math.Max(time, 0.1f);
    }
}

public enum DynoPhase { Idle, Launch, Shift, Settle, Pull, SpinDown }

/// <summary>
/// A run on the rollers, step by step: the car pulls away, goes up through the gears to the pull's gear, opens the throttle from low in
/// the engine's range to the end of its torque curve, and rolls out. The rollers are a weight the engine turns; power and torque are read while the
/// throttle is open.
/// </summary>
public sealed class DynoRun
{
    private const float Step = 0.001f;
    private readonly DynoCar _car;
    private readonly int _pullGear;
    private float _left, _clutch, _inPhase, _wobble;
    private readonly Random _random = new(7);

    public DynoRun(DynoCar car, int pullGear)
    {
        _car = car;
        _pullGear = Math.Clamp(pullGear, 0, car.Ratios.Count - 1);
        Rpm = car.Idle;
    }

    public DynoCar Car => _car;
    public DynoPhase Phase { get; private set; } = DynoPhase.Idle;
    public float Rpm { get; private set; }
    /// <summary>The rollers' surface speed, in m/s.</summary>
    public float Speed { get; private set; }
    /// <summary>The gear in: 0 for neutral, 1 for first.</summary>
    public int Gear { get; private set; }
    /// <summary>0 to 1.</summary>
    public float Throttle { get; private set; }
    /// <summary>What the engine gives now, in N·m.</summary>
    public float Torque { get; private set; }
    public float Horsepower => Torque * Rpm * 2 * MathF.PI / 60 / 745.7f;
    /// <summary>How far the wheels and the rollers have gone, in metres.</summary>
    public double Distance { get; private set; }
    public float Time { get; private set; }
    /// <summary>What the pull has read so far.</summary>
    public List<DynoPoint> Points { get; } = new();
    /// <summary>The pull's length in seconds, once it is over.</summary>
    public float? PullSeconds { get; private set; }
    public bool Running => Phase != DynoPhase.Idle;
    /// <summary>The pull reached the end of the curve.</summary>
    public bool Complete { get; private set; }
    public float TopSpeed { get; private set; }

    public void Start()
    {
        if (Running) return;
        Points.Clear();
        PullSeconds = null;
        Complete = false;
        TopSpeed = 0;
        Gear = 1;
        Go(DynoPhase.Launch);
    }

    /// <summary>Takes the foot off: the car rolls out.</summary>
    public void Stop()
    {
        if (Running && Phase != DynoPhase.SpinDown) Go(DynoPhase.SpinDown);
    }

    private void Go(DynoPhase phase) { Phase = phase; _inPhase = 0; }

    public void Advance(float seconds)
    {
        _left += Math.Min(seconds, 0.25f);
        while (_left >= Step) { _left -= Step; Tick(Step); }
    }

    private void Tick(float dt)
    {
        Time += dt;
        _inPhase += dt;
        float want = 0, clutch = 1, brake = 0;
        float idle = _car.Idle;
        switch (Phase)
        {
            case DynoPhase.Idle:
                clutch = 0;
                brake = _car.Load * 6;
                break;
            case DynoPhase.Launch:
                // the clutch bites while the engine is held up a little
                want = 0.4f;
                clutch = Math.Clamp(_inPhase / 0.9f, 0, 1);
                if (_inPhase > 0.4f && Synced() && _clutch > 0.95f) Go(_pullGear == 0 ? DynoPhase.Settle : DynoPhase.Shift);
                break;
            case DynoPhase.Shift when Gear - 1 < _pullGear:
                // up through the gears, each change where the next gear takes the engine to the pull's start
                want = 0.45f;
                if (_shift <= 0 && Synced() && (Rpm * _car.Ratios[Gear] / _car.Ratios[Gear - 1] >= _car.PullFrom * 1.05f || Rpm > _car.Redline * 0.8f))
                {
                    Gear++;
                    _shift = 0.32f;
                }
                break;
            case DynoPhase.Shift:
                if (_shift <= 0 && Synced()) Go(DynoPhase.Settle);
                break;
            case DynoPhase.Settle:
                // held steady at the pull's start
                want = Math.Clamp((_car.PullFrom - Rpm) * 0.004f + 0.15f, 0, 0.5f);
                brake = Rpm > _car.PullFrom * 1.03f ? _car.Load : 0;
                if (_inPhase > 0.7f && MathF.Abs(Rpm - _car.PullFrom) < _car.PullFrom * 0.06f) Go(DynoPhase.Pull);
                break;
            case DynoPhase.Pull:
                want = 1;
                break;
            case DynoPhase.SpinDown:
                // in gear until the engine is near idle, then neutral and the rollers' brake
                brake = _car.Load * (2 + 6 * Math.Clamp(_inPhase / 2.5f, 0, 1));
                if (Gear > 0 && Rpm < idle * 1.35f) Gear = 0;
                if (Gear == 0) clutch = 0;
                if (Gear == 0 && Speed < 0.05f) { Speed = 0; Go(DynoPhase.Idle); }
                break;
        }
        if (_shift > 0)
        {
            _shift -= dt;
            want = 0;
            clutch = Math.Clamp(1 - _shift / 0.12f, 0, 1);
        }
        if (Gear == 0) clutch = 0;
        float rate = want > Throttle ? 1 / 0.12f : 1 / 0.07f;
        Throttle += Math.Clamp(want - Throttle, -rate * dt, rate * dt);
        _clutch += Math.Clamp(clutch - _clutch, -20 * dt, 12 * dt);

        // the engine: open, it gives the curve; closed, its own drag; near idle the governor holds it
        float drag = _car.Drag(Rpm), give = Throttle * (_car.Torque(Rpm) + drag) - drag;
        if (Rpm < idle * 1.2f)
        {
            _wobble += ((float)_random.NextDouble() - 0.5f - _wobble) * 6 * dt;
            float hold = Math.Clamp((idle * (1 + _wobble * 0.12f) - Rpm) / idle * 6, -0.1f, 1) * _car.Peak * 0.6f;
            give = Math.Max(give, hold + give * 0.2f);
        }
        Torque = give;

        float k = Gear > 0 ? _car.Gearing(Gear - 1) : 0, inertia = _car.Inertia, rad = 2 * MathF.PI / 60;
        float braking = Speed > 0 ? (brake + 25 + Speed * 1.2f) : 0;
        if (Gear > 0 && _clutch > 0.95f && Synced())
        {
            float speed = Speed + (give * k - braking) / (_car.Load + inertia * k * k) * dt;
            Speed = Math.Max(speed, 0);
            Rpm = Speed * k / rad;
        }
        else
        {
            float slip = k > 0 ? Rpm - Speed * k / rad : 0;
            float held = Math.Clamp(slip * 0.02f, -1, 1) * _clutch * _car.Peak * 1.4f;
            Rpm = Math.Max(Rpm + (give - held) / inertia * dt / rad, idle * 0.5f);
            Speed = Math.Max(Speed + (held * k - braking) / _car.Load * dt, 0);
        }
        Distance += Speed * dt;
        TopSpeed = Math.Max(TopSpeed, Speed);

        if (Phase == DynoPhase.Pull)
        {
            if (Throttle >= 0.999f && (Points.Count == 0 || Rpm - Points[^1].Rpm >= (_car.Redline - _car.PullFrom) / 160)) Points.Add(new(Rpm, Horsepower, Torque));
            if (Rpm >= _car.Redline)
            {
                Rpm = _car.Redline;
                PullSeconds = _inPhase;
                Complete = true;
                Go(DynoPhase.SpinDown);
            }
            else if (_inPhase > 60) Go(DynoPhase.SpinDown);   // too weak a tune to reach the end
        }
    }

    private float _shift;
    private bool Synced() => Gear > 0 && MathF.Abs(Rpm - _car.RpmAt(Speed, Gear - 1)) < 25;
}
