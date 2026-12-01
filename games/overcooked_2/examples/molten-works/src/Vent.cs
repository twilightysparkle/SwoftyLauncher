using System.Collections.Generic;
using Swofty.Maps;
using Swofty.Overcooked2.Content;
using UnityEngine;
using ContentApi = Swofty.Overcooked2.Content.Content;

namespace MoltenWorks
{
    internal sealed class Vent
    {
        private const int Sparks = 10;
        private const int Puffs = 5;

        private readonly Works works;
        private readonly Cell cell;
        private readonly int group;
        private readonly bool lead;
        private readonly Transform root;
        private readonly Transform pool;
        private readonly Material poolMat;
        private readonly Transform fountain;
        private readonly Material fountainMat;
        private readonly Transform halo;
        private readonly Material haloMat;
        private readonly Transform crust;
        private readonly Transform grateGlow;
        private readonly Material grateMat;
        private readonly List<Transform> sparks = new List<Transform>();
        private readonly List<Transform> puffs = new List<Transform>();
        private readonly List<Material> puffMats = new List<Material>();
        private readonly Material sparkMat;
        private readonly Light light;
        private readonly GloomLight pool2;
        private readonly BoxCollider block;
        private readonly Vector3 axis;
        private readonly Vector3 centre;
        private readonly HashSet<GameObject> scorched = new HashSet<GameObject>();
        private int warned = -1;
        private int blew = -1;
        private int scorchedFor = -1;
        private bool solid;
        private readonly int index;

        internal Vent(Works works, GameObject go, Cell cell, int index)
        {
            this.works = works;
            this.cell = cell;
            this.index = index;
            group = index % 2;
            lead = index < 2;
            root = go.transform;
            centre = Kitchen.PosOf(cell, works.FloorY);
            poolMat = new Material(works.Lava);
            pool = works.Part("Vent lava", "vent-pool", poolMat, root).transform;
            pool.localPosition = new Vector3(0f, 0.03f, 0f);
            pool.gameObject.SetActive(false);
            grateMat = works.FxCopy();
            grateGlow = works.Part("Vent glow", "glow", grateMat, root).transform;
            grateGlow.localPosition = new Vector3(0f, 0.06f, 0f);
            grateGlow.localRotation = Quaternion.Euler(90f, 0f, 0f);
            grateGlow.localScale = Vector3.one * 0.9f;
            fountainMat = works.FxCopy();
            fountain = works.Part("Vent fountain", "fountain", fountainMat, root).transform;
            fountain.gameObject.SetActive(false);
            haloMat = works.FxCopy();
            halo = works.Part("Vent halo", "glow", haloMat, root).transform;
            halo.localPosition = new Vector3(0f, 0.7f, 0f);
            crust = works.Part("Vent crust", "crust", works.Opaque, root).transform;
            crust.localPosition = new Vector3(0f, 0.05f, 0f);
            crust.gameObject.SetActive(false);
            sparkMat = works.FxCopy();
            for (int i = 0; i < Sparks; i++)
            {
                Transform s = works.Part("Vent spark", "spark", sparkMat, root).transform;
                s.gameObject.SetActive(false);
                sparks.Add(s);
            }
            for (int i = 0; i < Puffs; i++)
            {
                Material m = works.FxCopy();
                Transform p = works.Part("Vent smoke", "smoke", m, root).transform;
                p.gameObject.SetActive(false);
                puffs.Add(p);
                puffMats.Add(m);
            }
            GameObject lamp = new GameObject("Vent light");
            lamp.transform.SetParent(root, false);
            lamp.transform.localPosition = new Vector3(0f, 0.9f, 0f);
            light = lamp.AddComponent<Light>();
            light.type = LightType.Point;
            light.color = new Color(1f, 0.45f, 0.1f);
            light.range = 3.2f;
            light.intensity = 0f;
            light.shadows = LightShadows.None;
            if (works.Gloom != null)
            {
                pool2 = works.Gloom.Light(centre, 1.6f, 0.2f);
                pool2.Warmth = new Color(1f, 0.4f, 0.1f, 0.05f);
            }
            GameObject wall = new GameObject("Vent block");
            int layer = LayerMask.NameToLayer("TableBlock");
            wall.layer = layer >= 0 ? layer : go.layer;
            wall.transform.SetParent(root, false);
            wall.transform.localPosition = new Vector3(0f, 0.6f, 0f);
            block = wall.AddComponent<BoxCollider>();
            block.size = new Vector3(Kitchen.CellSize.x * 0.9f, 1.2f, Kitchen.CellSize.z * 0.9f);
            block.enabled = false;
            bool sideX = Kitchen.Walkable(new Cell(cell.X + 1, cell.Z)) || Kitchen.Walkable(new Cell(cell.X - 1, cell.Z));
            bool sideZ = Kitchen.Walkable(new Cell(cell.X, cell.Z + 1)) || Kitchen.Walkable(new Cell(cell.X, cell.Z - 1));
            axis = sideX || !sideZ ? Vector3.right : Vector3.forward;
            works.Ctx.Log.Info("lava vent " + index + " at " + cell + " group " + group + " pushes along " + (axis.x != 0f ? "x" : "z"));
        }

        internal void Update(float t)
        {
            float local;
            VentPhase phase = VentClock.Phase(t, group, out local);
            int cycle = VentClock.Cycle(t, group);
            Fairness(t, cycle);
            float heat;
            switch (phase)
            {
                case VentPhase.Warn:
                    heat = 0.25f + 0.75f * (local / VentClock.Warn);
                    break;
                case VentPhase.Erupt:
                    heat = 1f;
                    break;
                case VentPhase.Cool:
                    heat = 1f - local / VentClock.Cool;
                    break;
                default:
                    heat = 0.18f + 0.06f * Mathf.Sin(t * 1.3f + cell.X);
                    break;
            }
            float flick = 0.85f + 0.3f * Works.Noise(t * 6f, cell.X * 3 + cell.Z);
            grateMat.color = new Color(1f, 0.6f + 0.3f * heat, 0.3f, Mathf.Clamp01(0.35f + 0.65f * heat) * flick);
            grateGlow.localScale = Vector3.one * (0.8f + 0.5f * heat);
            haloMat.color = new Color(1f, 0.55f, 0.2f, Mathf.Clamp01(heat * 0.75f) * flick);
            halo.localScale = Vector3.one * (0.8f + 1.6f * heat) * flick;
            Works.Face(halo);
            light.intensity = heat * 3.2f * flick;
            if (pool2 != null)
            {
                pool2.Warmth = new Color(1f, 0.42f, 0.1f, 0.05f + 0.3f * heat);
                pool2.Strength = 0.2f + 0.45f * heat;
                pool2.Radius = 1.4f + 1.2f * heat;
            }
            Eruption(phase, local, t);
            Smoke(phase, local);
            if (phase == VentPhase.Warn && warned != cycle)
            {
                warned = cycle;
                works.Sound("CookingWarning", "TimerShake");
            }
            if (phase == VentPhase.Erupt && blew != cycle)
            {
                blew = cycle;
                works.Sound("ShutterOpen", "UIPop");
            }
            if (!lead)
            {
                return;
            }
            if (phase == VentPhase.Warn)
            {
                works.Announce("VENTS ERUPTING!", new Color(1f, 0.78f, 0.4f), Mathf.Clamp01(local / 0.3f));
            }
            else if (phase == VentPhase.Erupt && local < 0.8f)
            {
                works.Announce("VENTS ERUPTING!", new Color(1f, 0.78f, 0.4f), 1f - local / 0.8f);
            }
        }

        private void Fairness(float t, int cycle)
        {
            if (!VentClock.Claims(t, group))
            {
                solid = false;
                block.enabled = false;
                return;
            }
            if (scorchedFor != cycle)
            {
                scorchedFor = cycle;
                scorched.Clear();
            }
            foreach (GameObject chef in ContentApi.Chefs)
            {
                if (chef == null || !Kitchen.IsLocal(chef) || scorched.Contains(chef))
                {
                    continue;
                }
                Vector3 d = chef.transform.position - centre;
                d.y = 0f;
                if (Mathf.Abs(d.x) < Kitchen.CellSize.x * 0.55f && Mathf.Abs(d.z) < Kitchen.CellSize.z * 0.55f)
                {
                    scorched.Add(chef);
                    ContentApi.PlayAnimation(works.Ctx.Id + "/scorched", chef);
                    works.Ctx.Log.Info("lava vent " + index + " scorched " + chef.name + " and pushed it off " + cell + " at " + t.ToString("0.0", System.Globalization.CultureInfo.InvariantCulture) + " s");
                }
            }
            bool clear = Kitchen.ClearCell(cell, axis, 5f);
            float local;
            if (VentClock.Phase(t, group, out local) == VentPhase.Erupt)
            {
                solid |= clear;
            }
            else
            {
                solid = false;
            }
            block.enabled = solid;
        }

        private void Eruption(VentPhase phase, float local, float t)
        {
            bool erupting = phase == VentPhase.Erupt;
            if (fountain.gameObject.activeSelf != erupting)
            {
                fountain.gameObject.SetActive(erupting);
            }
            bool pooled = erupting || phase == VentPhase.Cool;
            if (pool.gameObject.activeSelf != pooled)
            {
                pool.gameObject.SetActive(pooled);
            }
            if (crust.gameObject.activeSelf != (phase == VentPhase.Cool))
            {
                crust.gameObject.SetActive(phase == VentPhase.Cool);
            }
            if (pooled)
            {
                float grow = erupting ? Ease.InOut(local / 0.6f) : 1f;
                float fade = phase == VentPhase.Cool ? 1f - local / VentClock.Cool : 1f;
                pool.localScale = new Vector3(grow * (0.95f + 0.04f * Mathf.Sin(t * 3f)), 1f, grow * (0.95f + 0.04f * Mathf.Cos(t * 2.6f)));
                poolMat.color = new Color(1f, 0.55f + 0.45f * fade, 0.35f + 0.3f * fade, Mathf.Clamp01(fade * 1.2f));
                poolMat.mainTextureOffset = new Vector2(t * 0.05f, t * 0.03f);
            }
            if (erupting)
            {
                float rise = Ease.InOut(local / 0.35f);
                float fall = local > VentClock.Erupt - 0.8f ? (VentClock.Erupt - local) / 0.8f : 1f;
                float k = rise * fall;
                float wob = 1f + 0.12f * Mathf.Sin(t * 23f) + 0.08f * Mathf.Sin(t * 37f);
                fountain.localScale = new Vector3(0.9f * wob, k * (1.0f + 0.15f * Mathf.Sin(t * 17f)), 0.9f * wob);
                fountain.localRotation = Quaternion.Euler(0f, t * 90f, 0f);
                fountainMat.color = new Color(1f, 0.9f, 0.7f, 0.95f * k);
            }
            bool sparking = erupting || (phase == VentPhase.Warn && local > VentClock.Warn - 1f);
            for (int i = 0; i < sparks.Count; i++)
            {
                Transform s = sparks[i];
                if (s.gameObject.activeSelf != sparking)
                {
                    s.gameObject.SetActive(sparking);
                }
                if (!sparking)
                {
                    continue;
                }
                float life = 0.9f + 0.05f * i;
                float q = ((t + i * 0.37f) % life) / life;
                float a = i * 2.39f + cell.X;
                float out1 = 0.15f + 0.55f * q;
                float up = (erupting ? 2.6f : 1.0f) * q - 2.2f * q * q;
                s.localPosition = new Vector3(Mathf.Cos(a) * out1, 0.15f + Mathf.Max(0f, up), Mathf.Sin(a) * out1);
                s.localScale = Vector3.one * (0.16f * (1f - q) + 0.04f);
                Works.Face(s);
            }
            sparkMat.color = new Color(1f, 0.85f, 0.5f, 0.95f);
        }

        private void Smoke(VentPhase phase, float local)
        {
            bool smoking = phase == VentPhase.Warn || phase == VentPhase.Cool;
            for (int i = 0; i < puffs.Count; i++)
            {
                Transform p = puffs[i];
                if (p.gameObject.activeSelf != smoking)
                {
                    p.gameObject.SetActive(smoking);
                }
                if (!smoking)
                {
                    continue;
                }
                float q = ((local + i * 0.31f) % 1.4f) / 1.4f;
                p.localPosition = new Vector3(Mathf.Sin(i * 1.7f) * 0.25f, 0.2f + q * 1.4f, Mathf.Cos(i * 2.3f) * 0.25f);
                p.localScale = Vector3.one * (0.3f + 0.6f * q);
                Works.Face(p);
                puffMats[i].color = new Color(1f, 1f, 1f, 0.7f * (1f - q) * (phase == VentPhase.Warn ? Mathf.Clamp01(local) : 1f));
            }
        }
    }
}
