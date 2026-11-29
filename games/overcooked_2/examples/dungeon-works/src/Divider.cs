using System.Collections.Generic;
using Swofty.Overcooked2.Content;
using UnityEngine;

namespace DungeonWorks
{
    internal sealed class Divider
    {
        internal const float BeamY = 2.3f;
        internal const float BarsZ = 0.36f;
        private const int Reach = 12;

        internal readonly bool Found;
        internal readonly List<Cell> Cells = new List<Cell>();
        internal readonly Vector3 Along;
        internal readonly Vector3 Back;
        internal readonly float Floor;

        internal Divider(Works works, List<Gate> gates, Dictionary<Cell, Kind> props)
        {
            if (gates.Count == 0)
            {
                return;
            }
            Gate first = gates[0];
            Transform g = first.Root;
            Back = Flat(g.forward);
            Along = new Vector3(Back.z, 0f, -Back.x);
            Floor = g.position.y;
            Cell step = Mathf.Abs(Along.x) >= Mathf.Abs(Along.z) ? new Cell(Along.x >= 0f ? 1 : -1, 0) : new Cell(0, Along.z >= 0f ? 1 : -1);
            Cell lo = first.Cell;
            Cell hi = first.Cell;
            for (int i = 0; i < Reach && Blocked(new Cell(lo.X - step.X, lo.Z - step.Z), props); i++)
            {
                lo = new Cell(lo.X - step.X, lo.Z - step.Z);
            }
            for (int i = 0; i < Reach && Blocked(new Cell(hi.X + step.X, hi.Z + step.Z), props); i++)
            {
                hi = new Cell(hi.X + step.X, hi.Z + step.Z);
            }
            Transform root = new GameObject("Dungeon divider").transform;
            root.SetParent(works.transform, false);
            for (Cell c = lo; ; c = new Cell(c.X + step.X, c.Z + step.Z))
            {
                Cells.Add(c);
                Transform beam = works.Part("Divider beam", "beam", works.Opaque, root).transform;
                beam.position = Kitchen.PosOf(c, Floor + BeamY) + Back * BarsZ;
                beam.rotation = Quaternion.LookRotation(Back);
                if (c == hi)
                {
                    break;
                }
            }
            StaticBatchingUtility.Combine(root.gameObject);
            Found = true;
            works.Ctx.Log.Info("dungeon divider: " + Cells.Count + " cells from " + lo + " to " + hi);
        }

        private static Vector3 Flat(Vector3 v)
        {
            v.y = 0f;
            if (Mathf.Abs(v.x) >= Mathf.Abs(v.z))
            {
                return new Vector3(Mathf.Sign(v.x), 0f, 0f);
            }
            return new Vector3(0f, 0f, Mathf.Sign(v.z));
        }

        private static bool Blocked(Cell c, Dictionary<Cell, Kind> props)
        {
            return props.ContainsKey(c) || Kitchen.Occupant(c) != null;
        }
    }
}
