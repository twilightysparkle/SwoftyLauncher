using System;
using System.Collections.Generic;
using System.Globalization;
using System.Text;

namespace Swofty.Overcooked2.Core
{
    internal sealed class HotLoadResult
    {
        public readonly List<AddonInfo> Loaded = new List<AddonInfo>();
        public readonly List<AddonInfo> Failed = new List<AddonInfo>();

        public string Reason
        {
            get
            {
                List<string> parts = new List<string>();
                foreach (AddonInfo a in Failed)
                {
                    parts.Add(a.Id + ": " + a.Error);
                }
                return string.Join("; ", parts.ToArray());
            }
        }
    }

    internal static class AddonHotLoad
    {
        internal static event Action<HotLoadResult> Finished;

        internal static HotLoadResult Load(IList<string> dirs)
        {
            CoreHost host = CoreHost.Instance;
            if (host == null)
            {
                HotLoadResult none = new HotLoadResult();
                foreach (string d in dirs ?? new string[0])
                {
                    none.Failed.Add(new AddonInfo(d, d, "0.0.0", false, "Swofty Core isn't running"));
                }
                return none;
            }
            HotLoadResult result = host.LoadMoreAddons(dirs);
            Action<HotLoadResult> handler = Finished;
            if (handler != null)
            {
                try
                {
                    handler(result);
                }
                catch (Exception e)
                {
                    host.Log.Error("AddonHotLoad.Finished: " + Events.Describe(e));
                }
            }
            return result;
        }

        internal static List<string> Answer(HotLoadResult result)
        {
            List<string> events = new List<string>();
            if (result.Loaded.Count > 0)
            {
                events.Add(AddonsLoaded(result.Loaded));
            }
            if (result.Failed.Count > 0)
            {
                events.Add(AddonsFailed(result.Failed, result.Reason));
            }
            return events;
        }

        internal static string AddonsLoaded(IList<AddonInfo> addons)
        {
            return "{\"event\": \"addons_loaded\", \"addons\": " + List(addons) + "}";
        }

        internal static string AddonsFailed(IList<AddonInfo> addons, string reason)
        {
            return "{\"event\": \"addons_failed\", \"addons\": " + List(addons) + ", \"reason\": " + Json.Quote(reason ?? string.Empty) + "}";
        }

        private static string List(IList<AddonInfo> addons)
        {
            StringBuilder sb = new StringBuilder("[");
            for (int i = 0; i < addons.Count; i++)
            {
                if (i > 0)
                {
                    sb.Append(", ");
                }
                sb.Append("{\"id\": ").Append(Json.Quote(addons[i].Id)).Append(", \"version\": ").Append(Json.Quote(addons[i].Version)).Append('}');
            }
            return sb.Append(']').ToString();
        }

        internal static string Count(HotLoadResult r)
        {
            return r.Loaded.Count.ToString(CultureInfo.InvariantCulture) + " loaded, " + r.Failed.Count.ToString(CultureInfo.InvariantCulture) + " failed";
        }
    }
}
