using System.Collections.Generic;
using Swofty.Maps;
using Swofty.Overcooked2.Content;
using UnityEngine;

namespace DungeonWorks
{
    internal sealed class Cart
    {
        private const float WheelRadius = 0.2f;
        private const float RimHeight = 0.92f;

        private readonly Works works;
        private readonly Cell rails;
        private readonly Cell[] docks = new Cell[2];
        private readonly Vector3 axis;
        private readonly GameObject station;
        private readonly Transform body;
        private readonly List<Transform> wheels = new List<Transform>();
        private readonly List<Collider> solid = new List<Collider>();
        private readonly float y;
        private bool offGrid;
        private bool collidersOn = true;
        private CartLeg lastLeg = CartLeg.AtA;
        private float lastAlong;
        private float spin;
        private readonly float size = 1f;

        internal Cart(Works works, GameObject go, Cell cell)
        {
            this.works = works;
            rails = cell;
            Vector3 f = go.transform.forward;
            Cell step = Mathf.Abs(f.x) >= Mathf.Abs(f.z) ? new Cell(f.x >= 0f ? 1 : -1, 0) : new Cell(0, f.z >= 0f ? 1 : -1);
            Cell a = new Cell(cell.X - step.X, cell.Z - step.Z);
            Cell b = new Cell(cell.X + step.X, cell.Z + step.Z);
            GameObject atA = Kitchen.Occupant(a);
            GameObject atB = Kitchen.Occupant(b);
            if (IsCounter(atA))
            {
                docks[0] = a;
                docks[1] = b;
                station = atA;
            }
            else if (IsCounter(atB))
            {
                docks[0] = b;
                docks[1] = a;
                station = atB;
            }
            if (station == null)
            {
                throw new System.InvalidOperationException("mine rails at " + cell + " need a counter at " + a + " or " + b + " to be the cart");
            }
            Vector3 pa = Kitchen.PosOf(docks[0], 0f);
            Vector3 pb = Kitchen.PosOf(docks[1], 0f);
            axis = (pb - pa).normalized;
            y = station.transform.position.y;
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
            if (attach != null)
            {
                size = Mathf.Clamp((attach.position.y - y) / RimHeight, 0.75f, 1.3f);
            }
            body = new GameObject("Mine cart").transform;
            body.SetParent(station.transform, false);
            body.rotation = Quaternion.LookRotation(axis);
            body.localScale = Vector3.one * size;
            works.Part("Cart body", "cart-body", works.Opaque, body);
            foreach (float z in new[] { -0.3f, 0.3f })
            {
                foreach (float x in new[] { -0.56f, 0.56f })
                {
                    Transform w = works.Part("Wheel", "cart-wheel", works.Opaque, body).transform;
                    w.localPosition = new Vector3(x, WheelRadius, z);
                    wheels.Add(w);
                }
            }
            works.Ctx.Log.Info("mine cart: " + station.name + " rides " + docks[0] + " <-> " + docks[1] + " through " + rails);
        }

        private static bool IsCounter(GameObject go)
        {
            return go != null && go.GetComponent("ClientAttachStation") != null && go.GetComponent("PickupItemSpawner") == null && go.GetComponent("CookingStation") == null;
        }

        internal void Update(float t)
        {
            float local;
            CartLeg leg = CartClock.Leg(t, out local);
            float along = CartClock.Along(t);
            Vector3 pa = Kitchen.PosOf(docks[0], y);
            Vector3 pb = Kitchen.PosOf(docks[1], y);
            bool riding = leg == CartLeg.ToA || leg == CartLeg.ToB;
            if (riding)
            {
                if (!offGrid)
                {
                    Kitchen.TakeOffGrid(station);
                    offGrid = true;
                    Solid(false);
                }
                if (leg != lastLeg)
                {
                    works.Sound("MinecartFrontToBack", "MinecartLeftToRight", "UITransitionIn");
                }
                station.transform.position = Vector3.Lerp(pa, pb, along);
            }
            else if (offGrid)
            {
                Kitchen.MoveStation(station, docks[leg == CartLeg.AtA ? 0 : 1]);
                offGrid = false;
            }
            lastLeg = leg;
            float moved = (along - lastAlong) * Vector3.Distance(pa, pb);
            lastAlong = along;
            spin += moved / (WheelRadius * size) * Mathf.Rad2Deg;
            foreach (Transform w in wheels)
            {
                w.localRotation = Quaternion.Euler(spin, 0f, 0f);
            }
            float rock = riding ? Mathf.Sin(t * 19f) * 2.2f * Mathf.Sin(Mathf.PI * Mathf.Clamp01(local / CartClock.Ride)) : 0f;
            body.rotation = Quaternion.LookRotation(axis) * Quaternion.Euler(0f, 0f, rock);
            int claimed = CartClock.ClaimedDock(t);
            if (claimed >= 0)
            {
                bool clear = collidersOn || Kitchen.ClearCell(docks[claimed], axis, 4f);
                if (!riding && clear && !collidersOn)
                {
                    Solid(true);
                }
            }
            Kitchen.ClearItems(docks[leg == CartLeg.ToB || leg == CartLeg.AtB ? 1 : 0], axis);
            Kitchen.ClearItems(rails, new Vector3(-axis.z, 0f, axis.x));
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
