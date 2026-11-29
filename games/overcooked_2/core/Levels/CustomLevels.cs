using System;

namespace Swofty.Overcooked2.Core
{
    internal interface ILevelBackend
    {
        void Play(LevelFile level);

        void OpenEditor(LevelFile level);
    }

    internal static class CustomLevels
    {
        private static readonly object gate = new object();
        private static LevelFile current;
        private static LevelFile armed;

        public static LevelFile Current
        {
            get
            {
                lock (gate)
                {
                    return current;
                }
            }
        }

        public static LevelFile Pending
        {
            get
            {
                lock (gate)
                {
                    return armed;
                }
            }
        }

        public static event Action<LevelFile> Armed;

        public static Func<int> SwoftyPlayers;

        internal static ILevelBackend Backend;

        public static void Arm(LevelFile level)
        {
            if (level == null)
            {
                throw new ArgumentNullException("level");
            }
            lock (gate)
            {
                armed = level;
            }
            LogSink.Write(LogLevel.Info, Events.CoreTag, "custom level " + level.Id + " \"" + level.Name + "\" armed for " + level.Base.Scene);
            Events.Raise(Armed, level, "CustomLevels.Armed");
        }

        public static void Disarm()
        {
            lock (gate)
            {
                if (armed == null)
                {
                    return;
                }
                armed = null;
            }
            LogSink.Write(LogLevel.Info, Events.CoreTag, "custom level disarmed");
        }

        public static LevelFile Parse(string json)
        {
            return LevelJson.Parse(json);
        }

        public static string ToJson(LevelFile level)
        {
            return LevelJson.Write(level);
        }

        public static void Play(LevelFile level)
        {
            if (level == null)
            {
                throw new ArgumentNullException("level");
            }
            ILevelBackend backend = Backend;
            if (backend == null)
            {
                throw new InvalidOperationException("custom levels need the game; Swofty Core has not hooked it");
            }
            backend.Play(level);
        }

        internal static LevelFile TakeArmed(string scene)
        {
            lock (gate)
            {
                if (armed == null || armed.Base.Scene != scene)
                {
                    return null;
                }
                return armed;
            }
        }

        internal static void SetCurrent(LevelFile level)
        {
            lock (gate)
            {
                current = level;
            }
            if (level == null)
            {
                Levels.RaiseEnded();
            }
            else
            {
                Levels.RaiseStarted(Info(level));
            }
        }

        internal static LevelInfo Info(LevelFile level)
        {
            return new LevelInfo(level.Id, level.Name, level.Author, level.Description, level.Version, level.Base.Scene, level.Base.Title, level.Addons.ConvertAll(a => a.Id));
        }

        internal static void ResetForTests()
        {
            lock (gate)
            {
                current = null;
                armed = null;
            }
            Armed = null;
            SwoftyPlayers = null;
            Backend = null;
        }
    }
}
