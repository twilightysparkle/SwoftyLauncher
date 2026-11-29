using System;
using System.Collections.Generic;
using System.Globalization;

namespace Swofty.Overcooked2.Core
{
    internal sealed class ObjMesh
    {
        internal const int MaxVertices = 65000;

        public readonly List<float> Positions = new List<float>();
        public readonly List<float> Uvs = new List<float>();
        public readonly List<float> Normals = new List<float>();
        public readonly List<int> Triangles = new List<int>();
        public bool HasNormals;

        public int VertexCount
        {
            get { return Positions.Count / 3; }
        }

        internal static ObjMesh Parse(string text)
        {
            List<float[]> v = new List<float[]>();
            List<float[]> vt = new List<float[]>();
            List<float[]> vn = new List<float[]>();
            ObjMesh mesh = new ObjMesh();
            Dictionary<string, int> corners = new Dictionary<string, int>(StringComparer.Ordinal);
            bool anyNormal = false;
            string[] lines = text.Split('\n');
            for (int n = 0; n < lines.Length; n++)
            {
                string line = lines[n].Trim();
                int hash = line.IndexOf('#');
                if (hash >= 0)
                {
                    line = line.Substring(0, hash).Trim();
                }
                if (line.Length < 2)
                {
                    continue;
                }
                string[] parts = line.Split(new[] { ' ', '\t' }, StringSplitOptions.RemoveEmptyEntries);
                string where = "line " + (n + 1).ToString(CultureInfo.InvariantCulture);
                switch (parts[0])
                {
                    case "v":
                        v.Add(Floats(parts, 3, where));
                        break;
                    case "vt":
                        vt.Add(Floats(parts, 2, where));
                        break;
                    case "vn":
                        vn.Add(Floats(parts, 3, where));
                        break;
                    case "f":
                        if (parts.Length < 4)
                        {
                            throw new FormatException(where + ": a face needs at least 3 corners");
                        }
                        int[] face = new int[parts.Length - 1];
                        for (int i = 1; i < parts.Length; i++)
                        {
                            face[i - 1] = Corner(parts[i], v, vt, vn, mesh, corners, ref anyNormal, where);
                        }
                        for (int i = 1; i + 1 < face.Length; i++)
                        {
                            mesh.Triangles.Add(face[0]);
                            mesh.Triangles.Add(face[i]);
                            mesh.Triangles.Add(face[i + 1]);
                        }
                        break;
                }
            }
            if (mesh.Triangles.Count == 0)
            {
                throw new FormatException("the model has no faces");
            }
            mesh.HasNormals = anyNormal;
            return mesh;
        }

        private static int Corner(string token, List<float[]> v, List<float[]> vt, List<float[]> vn, ObjMesh mesh, Dictionary<string, int> corners, ref bool anyNormal, string where)
        {
            int existing;
            if (corners.TryGetValue(token, out existing))
            {
                return existing;
            }
            string[] ids = token.Split('/');
            int pi = Index(ids[0], v.Count, where, true);
            int ti = ids.Length > 1 && ids[1].Length > 0 ? Index(ids[1], vt.Count, where, false) : -1;
            int ni = ids.Length > 2 && ids[2].Length > 0 ? Index(ids[2], vn.Count, where, false) : -1;
            if (mesh.VertexCount >= MaxVertices)
            {
                throw new FormatException("the model has more than " + MaxVertices.ToString(CultureInfo.InvariantCulture) + " vertices");
            }
            float[] p = v[pi];
            mesh.Positions.Add(p[0]);
            mesh.Positions.Add(p[1]);
            mesh.Positions.Add(p[2]);
            float[] t = ti >= 0 ? vt[ti] : new float[] { 0f, 0f };
            mesh.Uvs.Add(t[0]);
            mesh.Uvs.Add(t[1]);
            float[] nn = ni >= 0 ? vn[ni] : new float[] { 0f, 1f, 0f };
            anyNormal |= ni >= 0;
            mesh.Normals.Add(nn[0]);
            mesh.Normals.Add(nn[1]);
            mesh.Normals.Add(nn[2]);
            int index = mesh.VertexCount - 1;
            corners[token] = index;
            return index;
        }

        private static int Index(string s, int count, string where, bool position)
        {
            int i;
            if (!int.TryParse(s, NumberStyles.AllowLeadingSign, CultureInfo.InvariantCulture, out i) || i == 0)
            {
                throw new FormatException(where + ": \"" + s + "\" is not an index");
            }
            int at = i > 0 ? i - 1 : count + i;
            if (at < 0 || at >= count)
            {
                throw new FormatException(where + ": " + (position ? "vertex" : "uv or normal") + " " + s + " does not exist");
            }
            return at;
        }

        private static float[] Floats(string[] parts, int need, string where)
        {
            if (parts.Length < need + 1)
            {
                throw new FormatException(where + ": \"" + parts[0] + "\" needs " + need.ToString(CultureInfo.InvariantCulture) + " numbers");
            }
            float[] f = new float[need];
            for (int i = 0; i < need; i++)
            {
                if (!float.TryParse(parts[i + 1], NumberStyles.Float, CultureInfo.InvariantCulture, out f[i]) || float.IsNaN(f[i]) || float.IsInfinity(f[i]))
                {
                    throw new FormatException(where + ": \"" + parts[i + 1] + "\" is not a number");
                }
            }
            return f;
        }

        internal float[] Bounds()
        {
            float[] b = { float.MaxValue, float.MaxValue, float.MaxValue, float.MinValue, float.MinValue, float.MinValue };
            for (int i = 0; i < Positions.Count; i += 3)
            {
                for (int k = 0; k < 3; k++)
                {
                    b[k] = Math.Min(b[k], Positions[i + k]);
                    b[k + 3] = Math.Max(b[k + 3], Positions[i + k]);
                }
            }
            return b;
        }
    }
}
