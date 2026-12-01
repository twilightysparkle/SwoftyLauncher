using System.Collections.Generic;
using Swofty.Maps;
using Swofty.Overcooked2.Content;
using UnityEngine;

namespace ClockworkWorks
{
    internal sealed class Turntable
    {
        private readonly Works works;
        private readonly Vector3 pivot;
        private readonly List<GameObject> members = new List<GameObject>();
        private readonly List<Vector3> offsets = new List<Vector3>();
        private readonly List<Quaternion> rests = new List<Quaternion>();
        private readonly Transform disc;
        private readonly Transform hub;
        private readonly float floor;
        private float lastAngle = float.NaN;
        private int settled;
        private bool turning;

        internal Turntable(Works works, GameObject go, Cell cell)
        {
            this.works = works;
            Vector3 f = go.transform.forward;
            int fx = Mathf.Abs(f.x) >= Mathf.Abs(f.z) ? (f.x >= 0f ? 1 : -1) : 0;
            int fz = fx == 0 ? (f.z >= 0f ? 1 : -1) : 0;
            int rx = fz;
            int rz = -fx;
            Cell[] cells =
            {
                new Cell(cell.X + fx, cell.Z + fz),
                new Cell(cell.X + fx + rx, cell.Z + fz + rz),
                new Cell(cell.X + 2 * fx + rx, cell.Z + 2 * fz + rz),
                new Cell(cell.X + 2 * fx, cell.Z + 2 * fz),
            };
            Vector3 sum = Vector3.zero;
            float top = 0f;
            floor = go.transform.position.y;
            foreach (Cell c in cells)
            {
                GameObject s = Kitchen.Occupant(c);
                if (s == null || !Kitchen.Movable(s))
                {
                    throw new System.InvalidOperationException("turntable at " + cell + " needs a movable station on " + c);
                }
                members.Add(s);
                sum += Kitchen.PosOf(c, floor);
                foreach (Transform t in s.GetComponentsInChildren<Transform>())
                {
                    if (t.name == "AttachPoint")
                    {
                        top = Mathf.Max(top, t.position.y);
                    }
                }
            }
            pivot = sum / 4f;
            foreach (GameObject s in members)
            {
                offsets.Add(s.transform.position - pivot);
                rests.Add(s.transform.rotation);
            }
            if (top <= floor + 0.3f)
            {
                top = floor + 1f;
            }
            disc = works.Part("Turntable", "turntable", works.Opaque, works.transform, new Vector3(pivot.x, floor + 0.005f, pivot.z), Vector3.zero);
            hub = works.Part("Turntable hub", "hub", works.Opaque, works.transform, new Vector3(pivot.x, top - 0.05f, pivot.z), Vector3.zero);
            works.Ctx.Log.Info("turntable: pivot " + pivot.ToString("F2") + " top " + top.ToString("F2") + " members " + Describe.Cells(members));
        }

        internal void Update(float t)
        {
            float limit = Kitchen.TimeLimit;
            float angle = Hour.TurntableAngle(t, limit);
            bool now = Hour.Turning(t, limit);
            if (now && !turning)
            {
                foreach (GameObject m in members)
                {
                    if (m != null)
                    {
                        Kitchen.TakeOffGrid(m);
                    }
                }
                works.Sound("ShutterOpen", "UITransitionIn");
                works.Ctx.Log.Info("turntable: turning at " + t.ToString("0.00"));
            }
            turning = now;
            if (angle != lastAngle)
            {
                lastAngle = angle;
                Quaternion q = Quaternion.Euler(0f, angle, 0f);
                for (int i = 0; i < members.Count; i++)
                {
                    if (members[i] == null)
                    {
                        continue;
                    }
                    members[i].transform.position = pivot + q * offsets[i];
                    members[i].transform.rotation = q * rests[i];
                }
                disc.rotation = q;
                hub.rotation = Quaternion.Euler(0f, -angle * 3f, 0f);
            }
            int quarters = Mathf.RoundToInt(angle / 90f);
            if (!turning && quarters != settled)
            {
                Settle(quarters, t);
            }
            float idle = Mathf.Sin(t * 2.4f) * 2f;
            if (!turning)
            {
                hub.rotation = Quaternion.Euler(0f, -angle * 3f + idle, 0f);
            }
        }

        private void Settle(int quarters, float t)
        {
            foreach (GameObject m in members)
            {
                if (m != null)
                {
                    Kitchen.TakeOffGrid(m);
                }
            }
            foreach (GameObject m in members)
            {
                if (m != null)
                {
                    Kitchen.PutOnGrid(m);
                }
            }
            settled = quarters;
            works.Ctx.Log.Info("turntable: settled at " + quarters * 90 + " degrees at " + t.ToString("0.00") + "; " + Describe.Cells(members));
        }
    }
}
