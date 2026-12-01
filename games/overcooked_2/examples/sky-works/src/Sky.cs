using System;
using System.Collections.Generic;
using Swofty.Maps;

namespace SkyWorks
{
    internal static class Sky
    {
        internal const float FirstGust = 22f;
        internal const float GustEvery = 30f;
        internal const float GustWarn = 3f;
        internal const float GustLength = 4.5f;
        internal const float StormStart = 105f;
        internal const float StormFade = 12f;
        internal const float FirstStrike = 128f;
        internal const float StrikeEvery = 30f;
        internal const float Warning = 4.5f;
        internal const float CraneDwell = 8f;
        internal const float CraneSwing = 3.5f;

        internal static float Cycle
        {
            get { return 2f * (CraneDwell + CraneSwing); }
        }

        private static float Repeat(float t, float length)
        {
            return t - (float)Math.Floor(t / length) * length;
        }

        internal static int GustIndex(float t)
        {
            return (int)Math.Floor((t - FirstGust + GustWarn + 1.5f) / GustEvery);
        }

        internal static float GustAt(int k)
        {
            return FirstGust + GustEvery * k;
        }

        internal static int GustDir(int k, int seed)
        {
            return new Rng(seed * 31 + k * 7 + 3).Next(100) < 50 ? 1 : -1;
        }

        internal static float GustPower(float t, out int index)
        {
            index = GustIndex(t);
            if (index < 0)
            {
                return 0f;
            }
            float local = t - GustAt(index);
            if (local < 0f || local > GustLength)
            {
                return 0f;
            }
            float up = Ease.InOut(local / 0.6f);
            float down = Ease.InOut((GustLength - local) / 0.9f);
            return Math.Min(up, down);
        }

        internal static float GustWarning(float t, out int index)
        {
            index = GustIndex(t);
            if (index < 0)
            {
                return 0f;
            }
            float local = t - (GustAt(index) - GustWarn);
            return local >= 0f && local < GustWarn ? local / GustWarn : 0f;
        }

        internal static float Storm(float t, float limit)
        {
            float start = Math.Min(StormStart, limit * 0.5f);
            return Ease.InOut((t - start) / StormFade);
        }

        internal static List<float> Strikes(float limit)
        {
            List<float> list = new List<float>();
            float first = Math.Min(FirstStrike, limit * 0.5f + 20f);
            for (float s = first; s < limit - 3f; s += StrikeEvery)
            {
                list.Add(s);
            }
            return list;
        }

        internal static List<float> Gusts(float limit)
        {
            List<float> list = new List<float>();
            for (int k = 0; GustAt(k) < limit - 2f; k++)
            {
                list.Add(GustAt(k));
            }
            return list;
        }

        internal static float CraneAlong(float t, out bool riding, out int toward)
        {
            float c = Repeat(Math.Max(0f, t), Cycle);
            if (c < CraneDwell)
            {
                riding = false;
                toward = 0;
                return 0f;
            }
            c -= CraneDwell;
            if (c < CraneSwing)
            {
                riding = true;
                toward = 1;
                return Ease.InOut(c / CraneSwing);
            }
            c -= CraneSwing;
            if (c < CraneDwell)
            {
                riding = false;
                toward = 1;
                return 1f;
            }
            c -= CraneDwell;
            riding = true;
            toward = 0;
            return 1f - Ease.InOut(c / CraneSwing);
        }

        internal static float CraneSoon(float t)
        {
            float c = Repeat(Math.Max(0f, t), Cycle);
            float half = CraneDwell + CraneSwing;
            float inHalf = Repeat(c, half);
            return inHalf < CraneDwell ? CraneDwell - inHalf : 0f;
        }
    }
}
