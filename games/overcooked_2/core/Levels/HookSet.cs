using System;
using System.Collections.Generic;

namespace Swofty.Overcooked2.Core
{
    internal sealed class HookSet
    {
        private readonly Action<string, Exception> failed;
        private readonly List<string> broken = new List<string>();

        internal HookSet(Action<string, Exception> failed)
        {
            this.failed = failed;
        }

        internal IList<string> Broken
        {
            get { return broken; }
        }

        internal void Install(string name, Action install)
        {
            try
            {
                install();
            }
            catch (Exception e)
            {
                broken.Add(name);
                failed(name, e);
            }
        }
    }
}
