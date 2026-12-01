using System;
using Swofty.Maps;

namespace ClockworkWorks
{
    internal enum CuckooPhase
    {
        Home,
        Open,
        Call,
        Dive,
        Swoop,
        Climb,
        Close,
    }

    internal static class Hour
    {
        internal const float Length = 30f;
        internal const float StartHour = 5f;
        internal const float TurnAt = 0.6f;
        internal const float Turn = 1.8f;
        internal const float Open = 0.4f;
        internal const float Call = 1.8f;
        internal const float Calls = 3f;
        internal const float Dive = 1.0f;
        internal const float Swoop = 2.0f;
        internal const float Climb = 1.6f;
        internal const float Close = 0.4f;
        internal const float Warn = 2.0f;
        internal const float PendulumPeriod = 3.2f;
        internal const float PendulumDegrees = 30f;

        internal static float Busy
        {
            get { return Open + Call + Dive + Swoop + Climb + Close; }
        }

        internal static int Strikes(float limit)
        {
            int n = 0;
            while ((n + 1) * Length + Busy < limit - 0.5f)
            {
                n++;
            }
            return n;
        }

        internal static int Strike(float t, float limit, out float local)
        {
            int k = (int)Math.Floor(t / Length);
            local = t - k * Length;
            if (k < 1 || k > Strikes(limit))
            {
                return -1;
            }
            return k;
        }

        internal static float ToNext(float t, float limit)
        {
            int k = (int)Math.Floor(t / Length) + 1;
            if (k > Strikes(limit))
            {
                return float.MaxValue;
            }
            return k * Length - t;
        }

        internal static float TurntableAngle(float t, float limit)
        {
            int done = 0;
            float partial = 0f;
            int strikes = Strikes(limit);
            for (int k = 1; k <= strikes; k++)
            {
                float s = k * Length + TurnAt;
                if (t >= s + Turn)
                {
                    done++;
                }
                else if (t > s)
                {
                    partial = Ease.InOut((t - s) / Turn);
                    break;
                }
                else
                {
                    break;
                }
            }
            return 90f * (done + partial);
        }

        internal static bool Turning(float t, float limit)
        {
            float local;
            int k = Strike(t, limit, out local);
            return k >= 1 && local > TurnAt && local < TurnAt + Turn;
        }

        internal static CuckooPhase Cuckoo(float t, float limit, out float local, out int strike)
        {
            float into;
            strike = Strike(t, limit, out into);
            local = 0f;
            if (strike < 1 || into >= Busy)
            {
                return CuckooPhase.Home;
            }
            float[] lengths = { Open, Call, Dive, Swoop, Climb, Close };
            CuckooPhase[] phases = { CuckooPhase.Open, CuckooPhase.Call, CuckooPhase.Dive, CuckooPhase.Swoop, CuckooPhase.Climb, CuckooPhase.Close };
            for (int i = 0; i < lengths.Length; i++)
            {
                if (into < lengths[i])
                {
                    local = into;
                    return phases[i];
                }
                into -= lengths[i];
            }
            return CuckooPhase.Home;
        }

        internal static float MinuteDegrees(float t)
        {
            return 360f * ((t % Length) / Length);
        }

        internal static float HourDegrees(float t)
        {
            return 30f * (StartHour + t / Length);
        }

        internal static float PendulumAngle(float t)
        {
            return PendulumDegrees * (float)Math.Sin(2.0 * Math.PI * t / PendulumPeriod);
        }

        internal static float PendulumSpeed(float t)
        {
            return (float)Math.Cos(2.0 * Math.PI * t / PendulumPeriod);
        }
    }
}
