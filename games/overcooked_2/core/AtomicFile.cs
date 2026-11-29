using System;
using System.IO;
using System.Threading;

namespace Swofty.Overcooked2.Core
{
    internal static class AtomicFile
    {
        internal const int Attempts = 8;

        internal static void Write(string path, byte[] bytes)
        {
            string tmp = path + ".tmp";
            File.WriteAllBytes(tmp, bytes);
            for (int attempt = 1; attempt <= Attempts; attempt++)
            {
                if (TryMoveOver(tmp, path))
                {
                    return;
                }
                Thread.Sleep(15 * attempt);
            }
            File.WriteAllBytes(path, bytes);
            try
            {
                File.Delete(tmp);
            }
            catch (Exception)
            {
            }
        }

        private static bool TryMoveOver(string tmp, string path)
        {
            try
            {
                if (!File.Exists(path))
                {
                    File.Move(tmp, path);
                    return true;
                }
                try
                {
                    File.Replace(tmp, path, null);
                    return true;
                }
                catch (NotSupportedException)
                {
                }
                catch (IOException)
                {
                }
                File.Delete(path);
                File.Move(tmp, path);
                return true;
            }
            catch (IOException)
            {
            }
            catch (UnauthorizedAccessException)
            {
            }
            return false;
        }
    }
}
