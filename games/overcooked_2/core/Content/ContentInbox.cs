using System;
using System.Collections.Generic;

namespace Swofty.Overcooked2.Core
{
    internal static class ContentInbox
    {
        internal static void LoadAddons(LevelCommand c, Action<string> send)
        {
            CoreHost host = CoreHost.Instance;
            if (c.Dirs == null || c.Dirs.Count == 0)
            {
                if (host != null)
                {
                    host.Log.Warn("inbox " + c.File + ": load_addons has no \"dirs\"");
                }
                send(AddonHotLoad.AddonsFailed(new List<AddonInfo>(), "load_addons has no \"dirs\""));
                return;
            }
            if (host != null)
            {
                host.Log.Info("inbox " + c.File + ": load_addons " + string.Join(", ", c.Dirs.ToArray()));
            }
            HotLoadResult result = AddonHotLoad.Load(c.Dirs);
            foreach (string json in AddonHotLoad.Answer(result))
            {
                send(json);
            }
        }
    }
}
