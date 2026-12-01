namespace MoltenWorks
{
    internal enum VentPhase
    {
        Idle,
        Warn,
        Erupt,
        Cool,
    }

    internal static class VentClock
    {
        internal const float First = 24f;
        internal const float Period = 32f;
        internal const float Stagger = 16f;
        internal const float Warn = 3f;
        internal const float Erupt = 7f;
        internal const float Cool = 2.5f;
        internal const float ClaimBefore = 0.7f;

        internal static float Local(float t, int group)
        {
            return t - First - group * Stagger;
        }

        internal static VentPhase Phase(float t, int group, out float local)
        {
            float into = Local(t, group);
            local = 0f;
            if (into < 0f)
            {
                return VentPhase.Idle;
            }
            into %= Period;
            local = into;
            if (into < Warn)
            {
                return VentPhase.Warn;
            }
            into -= Warn;
            if (into < Erupt)
            {
                local = into;
                return VentPhase.Erupt;
            }
            into -= Erupt;
            if (into < Cool)
            {
                local = into;
                return VentPhase.Cool;
            }
            local = into - Cool;
            return VentPhase.Idle;
        }

        internal static int Cycle(float t, int group)
        {
            float into = Local(t, group);
            return into < 0f ? -1 : (int)(into / Period);
        }

        internal static bool Claims(float t, int group)
        {
            float local;
            VentPhase p = Phase(t, group, out local);
            return p == VentPhase.Erupt || (p == VentPhase.Warn && local > Warn - ClaimBefore);
        }
    }

    internal enum SurgePhase
    {
        Calm,
        Warn,
        Surge,
        Ebb,
    }

    internal static class SurgeClock
    {
        internal const float First = 44f;
        internal const float Period = 28f;
        internal const float Warn = 3.5f;
        internal const float Surge = 6f;
        internal const float Ebb = 2f;

        internal static SurgePhase Phase(float t, out float local, out int row)
        {
            local = 0f;
            row = 0;
            if (t < First)
            {
                return SurgePhase.Calm;
            }
            int cycle = (int)((t - First) / Period);
            row = cycle % 2;
            float into = (t - First) % Period;
            local = into;
            if (into < Warn)
            {
                return SurgePhase.Warn;
            }
            into -= Warn;
            if (into < Surge)
            {
                local = into;
                return SurgePhase.Surge;
            }
            into -= Surge;
            if (into < Ebb)
            {
                local = into;
                return SurgePhase.Ebb;
            }
            local = into - Ebb;
            return SurgePhase.Calm;
        }

        internal static int Cycle(float t)
        {
            return t < First ? -1 : (int)((t - First) / Period);
        }
    }

    internal static class EmberClock
    {
        internal const float First = 12f;
        internal const float Period = 26f;
        internal const float Rise = 1.4f;
        internal const float Speed = 2.3f;
        internal const float Dive = 1.0f;

        internal static int Trip(float t, int index)
        {
            float into = t - First - index * (Period / 2f);
            return into < 0f ? -1 : (int)(into / Period);
        }

        internal static float Into(float t, int index)
        {
            float into = t - First - index * (Period / 2f);
            return into < 0f ? -1f : into % Period;
        }
    }
}
