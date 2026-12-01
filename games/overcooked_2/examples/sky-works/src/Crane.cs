using System.Collections.Generic;
using Swofty.Maps;
using Swofty.Overcooked2.Content;
using UnityEngine;

namespace SkyWorks
{
    internal sealed class Crane
    {
        private const float Lift = 0.55f;

        private readonly Works works;
        private readonly Cell mast;
        private readonly Cell[] docks = new Cell[2];
        private readonly Vector3 centre;
        private readonly float radius;
        private readonly float startAngle;
        private readonly float sweep;
        private readonly GameObject station;
        private readonly Transform boom;
        private readonly Transform drum;
        private readonly Transform rope;
        private readonly Transform cargo;
        private readonly List<Collider> solid = new List<Collider>();
        private readonly float y;
        private readonly float top;
        private readonly Vector3 axis;
        private bool offGrid;
        private bool collidersOn = true;
        private bool wasRiding;
        private float drumSpin;
        private float lastAlong;

        internal Crane(Works works, GameObject go, Cell cell)
        {
            this.works = works;
            mast = cell;
            Vector3 f = go.transform.forward;
            Cell step = Mathf.Abs(f.x) >= Mathf.Abs(f.z) ? new Cell(f.x >= 0f ? 1 : -1, 0) : new Cell(0, f.z >= 0f ? 1 : -1);
            Cell a = new Cell(cell.X - step.X, cell.Z - step.Z);
            Cell b = new Cell(cell.X + step.X, cell.Z + step.Z);
            GameObject atA = Kitchen.Occupant(a);
            GameObject atB = Kitchen.Occupant(b);
            if (Works.IsCounter(atA))
            {
                docks[0] = a;
                docks[1] = b;
                station = atA;
            }
            else if (Works.IsCounter(atB))
            {
                docks[0] = b;
                docks[1] = a;
                station = atB;
            }
            if (station == null)
            {
                throw new System.InvalidOperationException("the cargo crane at " + cell + " needs a counter at " + a + " or " + b + " to carry");
            }
            works.Platforms.Add(station);
            y = station.transform.position.y;
            top = Works.TopOf(station);
            centre = Kitchen.PosOf(mast, y);
            Vector3 pa = Kitchen.PosOf(docks[0], y) - centre;
            Vector3 pb = Kitchen.PosOf(docks[1], y) - centre;
            axis = (pb - pa).normalized;
            radius = pa.magnitude;
            startAngle = Mathf.Atan2(pa.z, pa.x);
            float end = Mathf.Atan2(pb.z, pb.x);
            float ccw = Mathf.Repeat(end - startAngle, Mathf.PI * 2f);
            Vector3 viaCcw = new Vector3(Mathf.Cos(startAngle + ccw / 2f), 0f, Mathf.Sin(startAngle + ccw / 2f));
            sweep = viaCcw.z <= 0f ? ccw : ccw - Mathf.PI * 2f;
            Transform attach = null;
            foreach (Transform c in station.GetComponentsInChildren<Transform>())
            {
                if (c.name == "AttachPoint")
                {
                    attach = c;
                }
            }
            foreach (Renderer r in station.GetComponentsInChildren<Renderer>())
            {
                if (attach == null || !r.transform.IsChildOf(attach))
                {
                    r.enabled = false;
                }
            }
            foreach (Collider c in station.GetComponentsInChildren<Collider>())
            {
                if (!c.isTrigger && (attach == null || !c.transform.IsChildOf(attach)))
                {
                    solid.Add(c);
                }
            }
            cargo = new GameObject("Crane pallet").transform;
            cargo.SetParent(station.transform, false);
            cargo.position = new Vector3(station.transform.position.x, top - 0.06f, station.transform.position.z);
            cargo.rotation = Quaternion.identity;
            works.Part("Pallet", "pallet", works.Opaque, cargo);
            works.Part("Bridle", "bridle", works.Opaque, cargo);
            boom = works.Part("Crane boom", "crane-boom", works.Opaque, go.transform).transform;
            boom.localPosition = new Vector3(0f, 2.35f, 0f);
            drum = works.Part("Crane drum", "crane-drum", works.Opaque, go.transform).transform;
            drum.localPosition = new Vector3(-0.18f, 0.55f, -0.25f);
            rope = works.Part("Crane rope", "rope", works.Opaque, null).transform;
            works.Ctx.Log.Info("cargo crane at " + cell + ": " + station.name + " swings " + docks[0] + " <-> " + docks[1] + " (radius " + radius.ToString("0.00") + ", sweep " + (sweep * Mathf.Rad2Deg).ToString("0") + ")");
        }

        private Vector3 At(float along)
        {
            float ang = startAngle + sweep * along;
            float lift = Lift * Mathf.Sin(Mathf.PI * along);
            return centre + new Vector3(Mathf.Cos(ang) * radius, lift, Mathf.Sin(ang) * radius);
        }

        internal void Update(float t)
        {
            bool riding;
            int toward;
            float along = Sky.CraneAlong(t, out riding, out toward);
            if (riding)
            {
                if (!offGrid)
                {
                    Kitchen.TakeOffGrid(station);
                    offGrid = true;
                    Solid(false);
                }
                if (!wasRiding)
                {
                    works.Sound("ShutterOpen", "UITransitionIn");
                }
                float sway = Mathf.Sin(t * 5.3f) * 0.05f * Mathf.Sin(Mathf.PI * along);
                station.transform.position = At(along) + new Vector3(axis.z, 0f, -axis.x) * sway;
            }
            else if (offGrid)
            {
                Kitchen.MoveStation(station, docks[toward]);
                offGrid = false;
            }
            wasRiding = riding;
            float soon = Sky.CraneSoon(t);
            if (!riding && soon < 1.2f)
            {
                works.Announce("CRANE AWAY!", new Color(1f, 0.86f, 0.5f), 0.55f);
            }
            if (!riding && !collidersOn)
            {
                bool clear = Kitchen.ClearCell(docks[toward], axis, 4f);
                if (clear)
                {
                    Solid(true);
                }
            }
            if (riding)
            {
                Cell next = docks[along > 0.5f ? 1 : 0];
                if (Mathf.Abs(along - 0.5f) > 0.2f)
                {
                    Kitchen.ClearCell(next, axis, 4f);
                }
                Kitchen.ClearItems(next, axis);
            }
            Vector3 p = station.transform.position;
            Vector3 flat = p - centre;
            flat.y = 0f;
            float yaw = Mathf.Atan2(flat.x, flat.z) * Mathf.Rad2Deg - 90f;
            boom.rotation = Quaternion.Euler(0f, yaw + 180f, 0f);
            Vector3 tip = boom.position + Quaternion.Euler(0f, yaw, 0f) * new Vector3(1.3f, -0.14f, 0f);
            Vector3 hook = new Vector3(p.x, top + (p.y - y) + 0.9f, p.z);
            Vector3 span = tip - hook;
            rope.position = hook;
            rope.rotation = Quaternion.FromToRotation(Vector3.up, span.normalized);
            rope.localScale = new Vector3(1f, span.magnitude, 1f);
            drumSpin += (along - lastAlong) * 900f;
            lastAlong = along;
            drum.localRotation = Quaternion.Euler(drumSpin, 0f, 0f);
        }

        private void Solid(bool on)
        {
            collidersOn = on;
            foreach (Collider c in solid)
            {
                if (c != null)
                {
                    c.enabled = on;
                }
            }
        }
    }
}
