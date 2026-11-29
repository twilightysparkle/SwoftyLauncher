using System;
using System.IO;

namespace Swofty.Overcooked2.Core
{
    internal static class HostPaths
    {
        internal static StringComparison Comparison
        {
            get { return Path.DirectorySeparatorChar == '\\' ? StringComparison.OrdinalIgnoreCase : StringComparison.Ordinal; }
        }
    }
}
