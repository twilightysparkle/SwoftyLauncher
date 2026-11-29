using System;
using System.Collections.Generic;
using System.Globalization;
using Swofty.Maps;

namespace DungeonWorks
{
    internal enum GatePhase
    {
        Up,
        Warn,
        Slam,
        Down,
        Rise,
    }

    internal static class GateClock
    {
        internal const float First = 30f;
        internal const float Period = 40f;
        internal const float Warn = 2.5f;
        internal const float Slam = 0.45f;
        internal const float Down = 12f;
        internal const float Rise = 1.8f;
        internal const float Raised = 1.75f;
        internal const float SolidBelow = 1.1f;

        internal static GatePhase Phase(float t, out float local)
        {
            local = 0f;
            if (t < First)
            {
                return GatePhase.Up;
            }
            float into = (t - First) % Period;
            local = into;
            if (into < Warn)
            {
                return GatePhase.Warn;
            }
            into -= Warn;
            if (into < Slam)
            {
                local = into;
                return GatePhase.Slam;
            }
            into -= Slam;
            if (into < Down)
            {
                local = into;
                return GatePhase.Down;
            }
            into -= Down;
            if (into < Rise)
            {
                local = into;
                return GatePhase.Rise;
            }
            local = into - Rise;
            return GatePhase.Up;
        }

        internal static int Cycle(float t)
        {
            return t < First ? -1 : (int)((t - First) / Period);
        }

        internal static float Height(float t)
        {
            float local;
            switch (Phase(t, out local))
            {
                case GatePhase.Warn:
                    return Raised - 0.04f * Math.Abs((float)Math.Sin(local * 31.0)) * Ease.Clamp01(local / Warn);
                case GatePhase.Slam:
                    {
                        float p = local / Slam;
                        return Raised * (1f - p * p);
                    }
                case GatePhase.Down:
                    {
                        if (local < 0.3f)
                        {
                            return 0.07f * (float)Math.Sin(Math.PI * local / 0.3f);
                        }
                        return 0f;
                    }
                case GatePhase.Rise:
                    return Raised * Ease.InOut(local / Rise);
                default:
                    return Raised;
            }
        }

        internal static bool Solid(float t)
        {
            float local;
            GatePhase p = Phase(t, out local);
            return (p == GatePhase.Slam || p == GatePhase.Down || p == GatePhase.Rise) && Height(t) < SolidBelow;
        }

        internal static bool Claims(float t)
        {
            float local;
            GatePhase p = Phase(t, out local);
            return p == GatePhase.Slam || p == GatePhase.Down || (p == GatePhase.Rise && Height(t) < SolidBelow);
        }
    }

    internal enum CartLeg
    {
        AtA,
        ToB,
        AtB,
        ToA,
    }

    internal static class CartClock
    {
        internal const float Dwell = 6f;
        internal const float Ride = 2.4f;
        internal const float ClaimBefore = 0.8f;

        internal static float Cycle
        {
            get { return 2f * (Dwell + Ride); }
        }

        internal static CartLeg Leg(float t, out float local)
        {
            float into = t < 0f ? 0f : t % Cycle;
            if (into < Dwell)
            {
                local = into;
                return CartLeg.AtA;
            }
            into -= Dwell;
            if (into < Ride)
            {
                local = into;
                return CartLeg.ToB;
            }
            into -= Ride;
            if (into < Dwell)
            {
                local = into;
                return CartLeg.AtB;
            }
            local = into - Dwell;
            return CartLeg.ToA;
        }

        internal static float Along(float t)
        {
            float local;
            switch (Leg(t, out local))
            {
                case CartLeg.ToB:
                    return Ease.InOut(local / Ride);
                case CartLeg.AtB:
                    return 1f;
                case CartLeg.ToA:
                    return 1f - Ease.InOut(local / Ride);
                default:
                    return 0f;
            }
        }

        internal static int ClaimedDock(float t)
        {
            float local;
            CartLeg leg = Leg(t, out local);
            if (leg == CartLeg.AtA)
            {
                return 0;
            }
            if (leg == CartLeg.AtB)
            {
                return 1;
            }
            if (local >= Ride - ClaimBefore)
            {
                return leg == CartLeg.ToB ? 1 : 0;
            }
            return -1;
        }
    }

    internal enum RatOutcome
    {
        None,
        Shoo,
        Steal,
        Miss,
    }

    internal struct RatDecision
    {
        internal RatOutcome Outcome;
        internal float At;
        internal string Item;

        internal static RatDecision Parse(string value)
        {
            RatDecision d = new RatDecision();
            if (string.IsNullOrEmpty(value))
            {
                return d;
            }
            string[] f = value.Split(new[] { ':' }, 3);
            float at;
            if (f.Length < 2 || !float.TryParse(f[1], NumberStyles.Float, CultureInfo.InvariantCulture, out at) || float.IsNaN(at))
            {
                return d;
            }
            switch (f[0])
            {
                case "shoo":
                    d.Outcome = RatOutcome.Shoo;
                    break;
                case "steal":
                    d.Outcome = RatOutcome.Steal;
                    d.Item = f.Length > 2 ? f[2] : string.Empty;
                    break;
                case "miss":
                    d.Outcome = RatOutcome.Miss;
                    break;
                default:
                    return d;
            }
            d.At = at;
            return d;
        }

        internal static string Shoo(float at)
        {
            return "shoo:" + at.ToString("0.00", CultureInfo.InvariantCulture);
        }

        internal static string Steal(float at, string item)
        {
            return "steal:" + at.ToString("0.00", CultureInfo.InvariantCulture) + ":" + Clean(item);
        }

        internal static string Miss(float at)
        {
            return "miss:" + at.ToString("0.00", CultureInfo.InvariantCulture);
        }

        private static string Clean(string s)
        {
            return (s ?? string.Empty).Replace('\t', ' ').Replace('\n', ' ').Replace('\r', ' ');
        }
    }

    internal enum RatPose
    {
        Hidden,
        Emerge,
        Run,
        Sniff,
        Grab,
        Shrug,
        Scared,
        Home,
        Dive,
    }

    internal struct RatState
    {
        internal int Trip;
        internal RatPose Pose;
        internal float Distance;
        internal float Local;
        internal bool Carrying;
        internal bool Back;
    }

    internal static class RatClock
    {
        internal const float First = 18f;
        internal const float Period = 26f;
        internal const float Emerge = 0.8f;
        internal const float Speed = 2.6f;
        internal const float Sniff = 2.2f;
        internal const float Grab = 0.4f;
        internal const float Shrug = 0.7f;
        internal const float Scared = 0.45f;
        internal const float HomeSpeed = 2.4f;
        internal const float FleeSpeed = 4.2f;
        internal const float Dive = 0.5f;
        internal const float GuestPatience = 3f;
        internal const float ShooGrace = 0.3f;

        internal static int TripAt(float t)
        {
            return t < First ? -1 : (int)((t - First) / Period);
        }

        internal static float Start(int trip)
        {
            return First + trip * Period;
        }

        internal static float Arrive(int trip, float distance)
        {
            return Start(trip) + Emerge + distance / Speed;
        }

        internal static float GrabAt(int trip, float distance)
        {
            return Arrive(trip, distance) + Sniff;
        }

        internal static bool CanShoo(int trip, float distance, float t, bool decided)
        {
            return !decided && trip >= 0 && t >= Start(trip) && t < GrabAt(trip, distance) + ShooGrace;
        }

        internal static int Target(string levelId, int trip, int targets)
        {
            if (targets <= 0)
            {
                return -1;
            }
            int last = -1;
            for (int k = 0; k <= trip; k++)
            {
                int pick = Pick(levelId, k, targets);
                if (pick == last && targets > 1)
                {
                    pick = (pick + 1 + new Rng(G.Hash(levelId + "/rat-again " + k)).Next(targets - 1)) % targets;
                }
                last = pick;
            }
            return last;
        }

        private static int Pick(string levelId, int trip, int targets)
        {
            return new Rng(G.Hash(levelId + "/rat " + trip)).Next(targets);
        }

        internal static RatState State(int trip, float distance, float t, RatDecision d, bool host)
        {
            RatState s = new RatState { Trip = trip, Pose = RatPose.Hidden };
            if (trip < 0)
            {
                return s;
            }
            float start = Start(trip);
            float local = t - start;
            if (local < 0f)
            {
                return s;
            }
            if (d.Outcome == RatOutcome.Shoo && t >= d.At)
            {
                float at = Math.Max(d.At, start);
                float from = Along(trip, distance, at);
                return Flee(s, from, t - at, FleeSpeed, Scared, false);
            }
            if (local < Emerge)
            {
                s.Pose = RatPose.Emerge;
                s.Local = local;
                return s;
            }
            float arrive = Arrive(trip, distance);
            if (t < arrive)
            {
                s.Pose = RatPose.Run;
                s.Distance = (t - start - Emerge) * Speed;
                s.Local = t - start - Emerge;
                return s;
            }
            float grab = GrabAt(trip, distance);
            if (d.Outcome == RatOutcome.Steal || d.Outcome == RatOutcome.Miss)
            {
                float at = Math.Max(d.At, grab);
                if (t >= at)
                {
                    bool steal = d.Outcome == RatOutcome.Steal;
                    return Flee(s, distance, t - at, HomeSpeed, steal ? Grab : Shrug, steal);
                }
            }
            else if (!host && t >= grab + GuestPatience)
            {
                return Flee(s, distance, t - grab - GuestPatience, HomeSpeed, Shrug, false);
            }
            s.Pose = RatPose.Sniff;
            s.Distance = distance;
            s.Local = t - arrive;
            return s;
        }

        internal static float Along(int trip, float distance, float t)
        {
            float run = t - Start(trip) - Emerge;
            return run <= 0f ? 0f : Math.Min(distance, run * Speed);
        }

        private static RatState Flee(RatState s, float from, float since, float speed, float pause, bool carrying)
        {
            s.Carrying = carrying;
            s.Back = true;
            if (since < pause)
            {
                s.Pose = carrying ? RatPose.Grab : (speed == FleeSpeed ? RatPose.Scared : RatPose.Shrug);
                s.Distance = from;
                s.Local = since;
                return s;
            }
            float run = since - pause;
            float left = from - run * speed;
            if (left > 0f)
            {
                s.Pose = RatPose.Home;
                s.Distance = left;
                s.Local = run;
                return s;
            }
            float over = -left / speed;
            if (over < Dive)
            {
                s.Pose = RatPose.Dive;
                s.Distance = 0f;
                s.Local = over;
                return s;
            }
            s.Pose = RatPose.Hidden;
            s.Carrying = false;
            return s;
        }
    }

    internal static class Lane
    {
        internal static List<int> Steps(int maxSteps, Func<int, int> kind)
        {
            List<int> found = new List<int>();
            for (int side = -1; side <= 1; side += 2)
            {
                for (int k = 1; k <= maxSteps; k++)
                {
                    int what = kind(side * k);
                    if (what == 0)
                    {
                        break;
                    }
                    if (what == 2)
                    {
                        found.Add(side * k);
                    }
                }
            }
            return found;
        }
    }
}
