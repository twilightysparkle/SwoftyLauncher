using System.Collections.Generic;
using Swofty.Maps;
using Swofty.Overcooked2.Content;
using UnityEngine;

namespace DungeonWorks
{
    internal sealed class Gate
    {
        private const int Links = 16;
        private const float LinkStep = 0.1f;
        private const float WinchY = 2.2f;
        private const float WinchX = 0.56f;
        private const float WheelRadius = 0.2f;
        private const float Front = -0.4f;
        private static readonly Color Open = new Color(0.35f, 1f, 0.45f);
        private static readonly Color Amber = new Color(1f, 0.62f, 0.12f);
        private static readonly Color Shut = new Color(1f, 0.12f, 0.08f);

        private readonly Works works;
        private readonly Cell cell;
        private readonly Transform root;
        private readonly Transform bars;
        private readonly Transform[,] links = new Transform[2, Links];
        private readonly Transform[] wheels = new Transform[2];
        private readonly Transform[] weights = new Transform[2];
        private readonly Transform bulb;
        private readonly Transform halo;
        private readonly Material bulbMat;
        private readonly Material haloMat;
        private readonly GloomLight pool;
        private readonly BoxCollider wall;
        private readonly List<Transform> dust = new List<Transform>();
        private readonly List<Material> dustMats = new List<Material>();
        private readonly bool lead;
        private int warned = -1;
        private int slammed = -1;
        private int raised = -1;
        private bool solid;

        internal Gate(Works works, GameObject go, Cell cell, bool lead)
        {
            this.works = works;
            this.cell = cell;
            this.lead = lead;
            root = go.transform;
            bars = works.Part("Portcullis", "portcullis", works.Opaque, root).transform;
            for (int side = 0; side < 2; side++)
            {
                float sx = side == 0 ? -1f : 1f;
                wheels[side] = works.Part("Winch", "winch-wheel", works.Opaque, root).transform;
                wheels[side].localPosition = new Vector3(sx * WinchX, WinchY, Front);
                weights[side] = works.Part("Counterweight", "weight", works.Opaque, root).transform;
                for (int i = 0; i < Links; i++)
                {
                    Transform l = works.Part("Link", "chain-link", works.Opaque, root).transform;
                    l.localRotation = Quaternion.Euler(0f, i % 2 == 0 ? 0f : 90f, 0f);
                    l.localScale = Vector3.one * 1.3f;
                    links[side, i] = l;
                }
            }
            Transform lamp = works.Part("Gate lamp", "lamp", works.Opaque, root).transform;
            lamp.localPosition = new Vector3(0f, 1.55f, -0.52f);
            lamp.localScale = Vector3.one * 1.7f;
            bulbMat = Assets.Clear(null, "#ffffff", 1f);
            bulb = Glow.Prop("Gate bulb", works.Mesh("bulb"), bulbMat, lamp).transform;
            haloMat = new Material(works.Fx);
            halo = Glow.Prop("Gate glow", works.Mesh("glow"), haloMat, root).transform;
            halo.position = bulb.TransformPoint(new Vector3(0f, 0.13f, 0f));
            if (works.Gloom != null)
            {
                pool = works.Gloom.Light(root.position + root.forward * -0.3f, 1.9f, 0.45f);
            }
            for (int i = 0; i < 6; i++)
            {
                Material m = new Material(works.Fx);
                Transform d = Glow.Prop("Dust", works.Mesh("dust"), m, root).transform;
                d.gameObject.SetActive(false);
                dust.Add(d);
                dustMats.Add(m);
            }
            GameObject block = new GameObject("Portcullis wall");
            int layer = LayerMask.NameToLayer("TableBlock");
            block.layer = layer >= 0 ? layer : go.layer;
            block.transform.SetParent(root, false);
            block.transform.localPosition = new Vector3(0f, 1.0f, 0f);
            wall = block.AddComponent<BoxCollider>();
            wall.size = new Vector3(Kitchen.CellSize.x * 1.02f, 2.0f, 0.3f);
            wall.enabled = false;
            Pose(GateClock.Raised, 0f);
        }

        internal Cell Cell
        {
            get { return cell; }
        }

        internal Transform Root
        {
            get { return root; }
        }

        internal float Height(float t)
        {
            return GateClock.Height(t);
        }

        internal void Update(float t)
        {
            float local;
            GatePhase phase = GateClock.Phase(t, out local);
            int cycle = GateClock.Cycle(t);
            float h = GateClock.Height(t);
            Pose(h, t);
            Lamp(phase, local, t);
            Fairness(t);
            Dust(phase, local, t);
            if (!lead)
            {
                return;
            }
            if (phase == GatePhase.Warn)
            {
                if (warned != cycle)
                {
                    warned = cycle;
                    works.Sound("DynamicStage04CryptGateClose", "CityDoorClose", "AirlockClose", "TimerShake");
                }
                float a = local < 0.25f ? local / 0.25f : 1f;
                works.Announce("GATES DOWN!", new Color(1f, 0.78f, 0.45f), a);
            }
            else if (phase == GatePhase.Slam || (phase == GatePhase.Down && local < 0.8f))
            {
                if (phase == GatePhase.Down && slammed != cycle)
                {
                    slammed = cycle;
                    works.Sound("MineCameraShake", "Impact", "EarthQuake", "ShutterOpen");
                }
                float a = phase == GatePhase.Slam ? 1f : 1f - local / 0.8f;
                works.Announce("GATES DOWN!", new Color(1f, 0.78f, 0.45f), a);
            }
            else if (phase == GatePhase.Rise)
            {
                if (raised != cycle)
                {
                    raised = cycle;
                    works.Sound("DynamicStage04CryptGateOpen", "CityDoorOpen", "AirlockOpen", "ShutterOpen");
                }
                float a = local < 0.25f ? local / 0.25f : (local > GateClock.Rise - 0.4f ? (GateClock.Rise - local) / 0.4f : 1f);
                works.Announce("GATES UP!", new Color(0.7f, 1f, 0.72f), a);
            }
        }

        private void Fairness(float t)
        {
            if (!GateClock.Claims(t))
            {
                solid = false;
                wall.enabled = false;
                return;
            }
            bool clear = Kitchen.ClearCell(cell, root.forward, 4.5f);
            if (GateClock.Solid(t))
            {
                solid |= clear;
            }
            else
            {
                solid = false;
            }
            wall.enabled = solid;
        }

        private void Pose(float h, float t)
        {
            float shake = 0f;
            float local;
            if (GateClock.Phase(t, out local) == GatePhase.Warn)
            {
                shake = Mathf.Sin(local * 47f) * 0.012f;
            }
            bars.localPosition = new Vector3(shake, h, 0f);
            float k = Mathf.Clamp01(h / GateClock.Raised);
            float turn = k * 300f;
            float weight = 0.35f + (1f - k) * 1.35f;
            for (int side = 0; side < 2; side++)
            {
                float sx = side == 0 ? -1f : 1f;
                wheels[side].localRotation = Quaternion.Euler(0f, 0f, sx * turn);
                float x = sx * (WinchX + WheelRadius * 0.85f) + shake;
                weights[side].localPosition = new Vector3(x, weight, Front);
                float topY = WinchY - 0.02f;
                for (int i = 0; i < Links; i++)
                {
                    float y = topY - i * LinkStep;
                    Transform l = links[side, i];
                    bool show = y > weight + 0.02f;
                    if (l.gameObject.activeSelf != show)
                    {
                        l.gameObject.SetActive(show);
                    }
                    if (show)
                    {
                        l.localPosition = new Vector3(x, y - 0.05f, Front);
                    }
                }
            }
        }

        private void Lamp(GatePhase phase, float local, float t)
        {
            Color c;
            float pulse = 1f;
            switch (phase)
            {
                case GatePhase.Warn:
                    {
                        bool on = Mathf.Repeat(local * 4f, 1f) < 0.55f;
                        c = on ? Shut : Amber * 0.35f;
                        pulse = on ? 1.25f : 0.5f;
                        break;
                    }
                case GatePhase.Slam:
                case GatePhase.Down:
                    c = Shut;
                    pulse = 1f + 0.12f * Mathf.Sin(t * 6f);
                    break;
                case GatePhase.Rise:
                    c = Color.Lerp(Amber, Open, Mathf.Clamp01(local / GateClock.Rise));
                    break;
                default:
                    c = Open;
                    pulse = 0.85f + 0.08f * Mathf.Sin(t * 1.7f + cell.X);
                    break;
            }
            bulbMat.color = new Color(Mathf.Min(1f, c.r * 0.6f + 0.4f), Mathf.Min(1f, c.g * 0.6f + 0.4f * c.g), Mathf.Min(1f, c.b * 0.6f + 0.3f * c.b), 1f);
            bool alarm = phase == GatePhase.Warn || phase == GatePhase.Slam || phase == GatePhase.Down;
            haloMat.color = new Color(c.r, c.g, c.b, (alarm ? 0.85f : 0.45f) * Mathf.Clamp01(pulse));
            halo.localScale = Vector3.one * (alarm ? 1.7f : 0.9f) * pulse;
            Camera cam = Kitchen.Camera;
            if (cam != null)
            {
                halo.rotation = Quaternion.LookRotation(halo.position - cam.transform.position);
            }
            if (pool != null)
            {
                pool.Warmth = new Color(c.r, c.g, c.b, (alarm ? 0.32f : 0.05f) * Mathf.Clamp01(pulse));
                pool.Strength = alarm ? 0.55f : 0.3f;
                pool.Radius = alarm ? 1.9f : 1.4f;
            }
        }

        private void Dust(GatePhase phase, float local, float t)
        {
            if (phase == GatePhase.Down && local < 1.1f)
            {
                float p = local / 1.1f;
                for (int i = 0; i < dust.Count; i++)
                {
                    Transform d = dust[i];
                    d.gameObject.SetActive(true);
                    float side = i % 2 == 0 ? -1f : 1f;
                    float spread = (0.15f + 0.65f * Ease.InOut(p)) * (1f + (i / 2) * 0.25f);
                    d.localPosition = new Vector3(-0.45f + 0.45f * (i / 2), 0.12f + p * 0.35f, side * spread);
                    d.localScale = Vector3.one * (0.35f + 0.6f * p);
                    Face(d);
                    dustMats[i].color = new Color(1f, 1f, 1f, 0.9f * (1f - p));
                }
                return;
            }
            if (phase == GatePhase.Warn)
            {
                for (int i = 0; i < dust.Count; i++)
                {
                    Transform d = dust[i];
                    float cycle = 0.7f;
                    float q = ((local + i * 0.23f) % cycle) / cycle;
                    d.gameObject.SetActive(true);
                    d.localPosition = new Vector3(-0.5f + i * 0.2f, WinchY - 0.1f - q * 2.4f, -0.2f);
                    d.localScale = Vector3.one * 0.12f;
                    Face(d);
                    dustMats[i].color = new Color(1f, 1f, 1f, 0.8f * (1f - q));
                }
                return;
            }
            for (int i = 0; i < dust.Count; i++)
            {
                if (dust[i].gameObject.activeSelf)
                {
                    dust[i].gameObject.SetActive(false);
                }
            }
        }

        private static void Face(Transform d)
        {
            Camera cam = Kitchen.Camera;
            if (cam != null)
            {
                d.rotation = Quaternion.LookRotation(d.position - cam.transform.position);
            }
        }
    }
}
