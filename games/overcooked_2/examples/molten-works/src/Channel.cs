using System;
using System.Collections.Generic;
using Swofty.Maps;
using Swofty.Overcooked2.Content;
using UnityEngine;
using ContentApi = Swofty.Overcooked2.Content.Content;

namespace MoltenWorks
{
    internal sealed class Channel
    {
        private const float Depth = 0.55f;
        private const int Bubbles = 14;

        private readonly Works works;
        private readonly List<Cell> cells;
        private readonly Transform root;
        private readonly Material lavaMat;
        private readonly Material glowMat;
        private readonly List<Transform> glows = new List<Transform>();
        private readonly List<Transform> bubbles = new List<Transform>();
        private readonly List<Material> bubbleMats = new List<Material>();
        private readonly List<Light> lights = new List<Light>();
        private readonly List<GloomLight> pools = new List<GloomLight>();
        private readonly List<Row> rows = new List<Row>();
        private readonly Vector3 centre;
        private readonly float lavaY;
        private int warned = -1;
        private int surged = -1;

        private sealed class Row
        {
            internal readonly List<GameObject> Stations = new List<GameObject>();
            internal readonly List<Cell> Cells = new List<Cell>();
            internal int Z;
            internal float Top;
            internal Transform Wave;
            internal Material WaveMat;
            internal Material FountMat;
            internal readonly List<Transform> Flames = new List<Transform>();
            internal Light Light;
            internal BoxCollider Block;
            internal float X0;
            internal float X1;
            internal bool Solid;
            internal int ScorchedFor = -1;
            internal readonly HashSet<GameObject> Scorched = new HashSet<GameObject>();
        }

        internal Channel(Works works, List<Cell> cells)
        {
            this.works = works;
            this.cells = cells;
            root = new GameObject("Lava channel").transform;
            root.SetParent(works.transform, false);
            lavaY = works.FloorY - Depth;
            lavaMat = new Material(works.Lava);
            glowMat = works.FxCopy();
            Vector3 sum = Vector3.zero;
            int minZ = int.MaxValue;
            int maxZ = int.MinValue;
            foreach (Cell c in cells)
            {
                Vector3 p = Kitchen.PosOf(c, lavaY);
                sum += p;
                minZ = Math.Min(minZ, c.Z);
                maxZ = Math.Max(maxZ, c.Z);
                Transform tile = works.Part("Lava", "lava-tile", lavaMat, root).transform;
                tile.position = p;
                tile.localScale = new Vector3(1.04f, 1f, 1.04f);
                Transform walls = works.Part("Lava glow", "glow", glowMat, root).transform;
                walls.position = p + Vector3.up * 0.35f;
                walls.rotation = Quaternion.Euler(90f, 0f, 0f);
                walls.localScale = Vector3.one * 1.9f;
                glows.Add(walls);
            }
            centre = sum / Mathf.Max(1, cells.Count);
            for (int i = 0; i < Bubbles; i++)
            {
                Material m = works.FxCopy();
                Transform b = works.Part("Lava bubble", "ring", m, root).transform;
                bubbles.Add(b);
                bubbleMats.Add(m);
            }
            int lit = 0;
            for (int z = minZ; z <= maxZ; z += 3)
            {
                if (lit >= 3)
                {
                    break;
                }
                GameObject lamp = new GameObject("Lava light");
                lamp.transform.SetParent(root, false);
                lamp.transform.position = new Vector3(centre.x, works.FloorY + 0.25f, Kitchen.PosOf(new Cell(0, z), 0f).z + Kitchen.CellSize.z);
                Light l = lamp.AddComponent<Light>();
                l.type = LightType.Point;
                l.color = new Color(1f, 0.42f, 0.08f);
                l.range = 4.2f;
                l.intensity = 2.4f;
                l.shadows = LightShadows.None;
                lights.Add(l);
                lit++;
            }
            if (works.Gloom != null)
            {
                foreach (Cell c in cells)
                {
                    if ((c.X + c.Z) % 2 != 0)
                    {
                        continue;
                    }
                    GloomLight g = works.Gloom.Light(Kitchen.PosOf(c, works.FloorY), 2.2f, 0.55f);
                    g.Warmth = new Color(1f, 0.38f, 0.08f, 0.32f);
                    pools.Add(g);
                }
            }
            FindConveyors(minZ, maxZ);
            works.Ctx.Log.Info("lava channel: " + cells.Count + " cells, lava at y " + lavaY.ToString("0.00") + ", conveyor rows " + rows.Count + (rows.Count > 0 ? " (" + string.Join(", ", rows.ConvertAll(r => "z " + r.Z + " x" + r.Stations.Count).ToArray()) + ")" : ""));
        }

        internal int Conveyors
        {
            get
            {
                int n = 0;
                foreach (Row r in rows)
                {
                    n += r.Stations.Count;
                }
                return n;
            }
        }

        private void FindConveyors(int minZ, int maxZ)
        {
            HashSet<int> xs = new HashSet<int>();
            foreach (Cell c in cells)
            {
                xs.Add(c.X);
            }
            foreach (int z in new[] { maxZ + 1, minZ - 1 })
            {
                Row row = new Row { Z = z };
                foreach (GameObject s in Kitchen.Stations)
                {
                    if (s == null || s.name.IndexOf("travelator", StringComparison.OrdinalIgnoreCase) < 0)
                    {
                        continue;
                    }
                    Cell c = Kitchen.CellOfStation(s);
                    if (c.Z == z)
                    {
                        row.Stations.Add(s);
                        row.Cells.Add(c);
                    }
                }
                if (row.Stations.Count == 0)
                {
                    continue;
                }
                row.Top = works.FloorY + 0.55f;
                foreach (Transform t in row.Stations[0].GetComponentsInChildren<Transform>())
                {
                    if (t.name == "AttachPoint")
                    {
                        row.Top = t.position.y;
                        break;
                    }
                }
                float x0 = float.MaxValue;
                float x1 = float.MinValue;
                foreach (Cell c in row.Cells)
                {
                    float x = Kitchen.PosOf(c, 0f).x;
                    x0 = Mathf.Min(x0, x);
                    x1 = Mathf.Max(x1, x);
                }
                row.X0 = x0;
                row.X1 = x1;
                Vector3 mid = new Vector3((x0 + x1) / 2f, row.Top + 0.04f, Kitchen.PosOf(new Cell(0, z), 0f).z);
                row.WaveMat = new Material(works.Lava);
                row.Wave = works.Part("Surge", "lava-tile", row.WaveMat, root).transform;
                row.Wave.position = mid;
                row.Wave.localScale = new Vector3((x1 - x0 + Kitchen.CellSize.x) / 1.2f, 1f, 0.9f);
                row.Wave.gameObject.SetActive(false);
                row.FountMat = works.FxCopy();
                for (int i = 0; i < row.Cells.Count; i++)
                {
                    Transform f = works.Part("Surge flame", "flame", row.FountMat, root).transform;
                    f.position = Kitchen.PosOf(row.Cells[i], row.Top);
                    f.gameObject.SetActive(false);
                    row.Flames.Add(f);
                }
                GameObject lamp = new GameObject("Surge light");
                lamp.transform.SetParent(root, false);
                lamp.transform.position = mid + Vector3.up * 0.8f;
                row.Light = lamp.AddComponent<Light>();
                row.Light.type = LightType.Point;
                row.Light.color = new Color(1f, 0.5f, 0.12f);
                row.Light.range = 4f;
                row.Light.intensity = 0f;
                row.Light.shadows = LightShadows.None;
                GameObject wall = new GameObject("Surge block");
                int layer = LayerMask.NameToLayer("TableBlock");
                wall.layer = layer >= 0 ? layer : 0;
                wall.transform.SetParent(root, false);
                wall.transform.position = new Vector3(mid.x, row.Top + 0.6f, mid.z);
                row.Block = wall.AddComponent<BoxCollider>();
                row.Block.size = new Vector3(x1 - x0 + Kitchen.CellSize.x * 0.9f, 1.2f, Kitchen.CellSize.z * 0.9f);
                row.Block.enabled = false;
                rows.Add(row);
            }
        }

        internal void Update(float t)
        {
            lavaMat.mainTextureOffset = new Vector2(Mathf.Sin(t * 0.1f) * 0.05f, t * 0.04f);
            float throb = 0.8f + 0.2f * Mathf.Sin(t * 1.7f);
            float local;
            int rowIndex;
            SurgePhase phase = SurgeClock.Phase(t, out local, out rowIndex);
            float swell = phase == SurgePhase.Warn ? local / SurgeClock.Warn : phase == SurgePhase.Surge ? 1f : phase == SurgePhase.Ebb ? 1f - local / SurgeClock.Ebb : 0f;
            lavaMat.color = new Color(1f, 0.85f + 0.15f * swell, 0.8f + 0.2f * swell, 1f);
            glowMat.color = new Color(1f, 0.55f, 0.2f, (0.35f + 0.35f * swell) * throb);
            for (int i = 0; i < lights.Count; i++)
            {
                lights[i].intensity = (2.0f + 1.6f * swell) * (0.85f + 0.3f * Works.Noise(t * 2.5f, i * 7));
            }
            foreach (GloomLight g in pools)
            {
                g.Strength = 0.5f + 0.25f * swell;
            }
            for (int i = 0; i < bubbles.Count; i++)
            {
                Cell c = cells[(i * 7 + (int)((t + i * 0.9f) / 2.2f) * 3) % cells.Count];
                float q = ((t + i * 0.9f) % 2.2f) / 2.2f;
                Vector3 p = Kitchen.PosOf(c, lavaY + 0.03f) + new Vector3(Mathf.Sin(i * 3.1f) * 0.35f, 0f, Mathf.Cos(i * 1.7f) * 0.35f);
                bubbles[i].position = p;
                bubbles[i].rotation = Quaternion.Euler(90f, 0f, 0f);
                bubbles[i].localScale = Vector3.one * (0.1f + 0.45f * q) * (1f + swell);
                bubbleMats[i].color = new Color(1f, 0.8f, 0.4f, 0.9f * (1f - q));
            }
            for (int r = 0; r < rows.Count; r++)
            {
                Surge(rows[r], r == rowIndex % Mathf.Max(1, rows.Count) ? phase : SurgePhase.Calm, local, t);
            }
            int cycle = SurgeClock.Cycle(t);
            if (rows.Count == 0)
            {
                return;
            }
            if (phase == SurgePhase.Warn)
            {
                if (warned != cycle)
                {
                    warned = cycle;
                    works.Sound("TimerShake", "CookingWarning");
                }
                works.Announce("LAVA SURGE!", new Color(1f, 0.6f, 0.25f), Mathf.Clamp01(local / 0.3f));
            }
            else if (phase == SurgePhase.Surge)
            {
                if (surged != cycle)
                {
                    surged = cycle;
                    works.Sound("ShutterOpen", "UIPop");
                }
                if (local < 0.8f)
                {
                    works.Announce("LAVA SURGE!", new Color(1f, 0.6f, 0.25f), 1f - local / 0.8f);
                }
            }
        }

        private void Surge(Row row, SurgePhase phase, float local, float t)
        {
            bool up = phase == SurgePhase.Surge || phase == SurgePhase.Ebb || (phase == SurgePhase.Warn && local > SurgeClock.Warn - 0.8f);
            if (row.Wave.gameObject.activeSelf != up)
            {
                row.Wave.gameObject.SetActive(up);
            }
            float level;
            switch (phase)
            {
                case SurgePhase.Warn:
                    level = Mathf.Clamp01((local - (SurgeClock.Warn - 0.8f)) / 0.8f) * 0.6f;
                    break;
                case SurgePhase.Surge:
                    level = 0.6f + 0.4f * Ease.InOut(local / 0.4f);
                    break;
                case SurgePhase.Ebb:
                    level = 1f - local / SurgeClock.Ebb;
                    break;
                default:
                    level = 0f;
                    break;
            }
            if (up)
            {
                Vector3 p = row.Wave.position;
                p.y = row.Top - 0.25f + 0.32f * level;
                row.Wave.position = p;
                row.WaveMat.mainTextureOffset = new Vector2(t * 0.3f, t * 0.05f);
                row.WaveMat.color = new Color(1f, 0.9f, 0.8f, Mathf.Clamp01(level * 1.5f));
            }
            bool flames = phase == SurgePhase.Surge;
            for (int i = 0; i < row.Flames.Count; i++)
            {
                Transform f = row.Flames[i];
                if (f.gameObject.activeSelf != flames)
                {
                    f.gameObject.SetActive(flames);
                }
                if (flames)
                {
                    float k = 0.8f + 0.5f * Works.Noise(t * 5f, i * 3 + row.Z);
                    f.localScale = new Vector3(2.2f, 2.4f * k, 2.2f);
                    f.rotation = Quaternion.Euler(0f, t * 40f + i * 30f, 0f);
                }
            }
            row.FountMat.color = new Color(1f, 0.9f, 0.7f, 0.9f);
            row.Light.intensity = phase == SurgePhase.Warn ? 2.5f * local / SurgeClock.Warn : level * 4f;
            Walkway(row, phase, local, t);
        }

        private void Walkway(Row row, SurgePhase phase, float local, float t)
        {
            bool claims = phase == SurgePhase.Surge || (phase == SurgePhase.Warn && local > SurgeClock.Warn - 0.7f);
            if (!claims)
            {
                row.Solid = false;
                row.Block.enabled = false;
                return;
            }
            int cycle = SurgeClock.Cycle(t);
            if (row.ScorchedFor != cycle)
            {
                row.ScorchedFor = cycle;
                row.Scorched.Clear();
            }
            bool clear = true;
            float midX = (row.X0 + row.X1) / 2f;
            float rowZ = Kitchen.PosOf(new Cell(0, row.Z), 0f).z;
            foreach (GameObject chef in ContentApi.Chefs)
            {
                if (chef == null || !Kitchen.IsLocal(chef))
                {
                    continue;
                }
                Vector3 p = chef.transform.position;
                if (Mathf.Abs(p.z - rowZ) >= Kitchen.CellSize.z * 0.55f || p.x < row.X0 - Kitchen.CellSize.x * 0.55f || p.x > row.X1 + Kitchen.CellSize.x * 0.55f)
                {
                    continue;
                }
                clear = false;
                Kitchen.Shove(chef, new Vector3(p.x < midX ? -6f : 6f, 0f, 0f), 0.2f);
                if (row.Scorched.Add(chef))
                {
                    ContentApi.PlayAnimation(works.Ctx.Id + "/scorched", chef);
                    works.Ctx.Log.Info("lava surge on walkway z " + row.Z + " scorched " + chef.name + " at " + Kitchen.CellOf(p) + " and threw it off at " + t.ToString("0.0", System.Globalization.CultureInfo.InvariantCulture) + " s");
                }
            }
            row.Solid = phase == SurgePhase.Surge && (row.Solid || clear);
            row.Block.enabled = row.Solid;
        }
    }
}
