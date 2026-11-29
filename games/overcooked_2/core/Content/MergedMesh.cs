using System;

namespace Swofty.Overcooked2.Core
{
    internal static class MergedMesh
    {
        internal static bool Collapse(int[] triangles, int start, int count)
        {
            if (triangles == null || start < 0 || count < 0 || count % 3 != 0 || start > triangles.Length - count)
            {
                return false;
            }
            if (count == 0)
            {
                return true;
            }
            int keep = triangles[start];
            for (int i = start; i < start + count; i++)
            {
                triangles[i] = keep;
            }
            return true;
        }

        internal static bool Owns(string mergedName, string pieceName)
        {
            if (mergedName == null || pieceName == null)
            {
                return false;
            }
            return mergedName == pieceName || mergedName.StartsWith(pieceName + " (UnityEngine.GameObject) ", StringComparison.Ordinal);
        }
    }
}
