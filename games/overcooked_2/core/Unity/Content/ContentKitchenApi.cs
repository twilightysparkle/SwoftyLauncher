using System;
using System.Collections.Generic;
using System.Reflection;
using HarmonyLib;
using Swofty.Overcooked2.Content;
using UnityEngine;

namespace Swofty.Overcooked2.Core
{
    internal sealed class ContentKitchenApi : IKitchenRuntime
    {
        private Component flow;
        private float timeLimit = -1f;
        private string scene;

        internal void Reset()
        {
            audio = null;
            sounds = null;
            solidMask = -1;
            floorMask = -1;
            flow = null;
            timeLimit = -1f;
            scene = null;
        }

        public bool Active
        {
            get { return Grid != null; }
        }

        private static Component Grid
        {
            get
            {
                Type gm = R.T("GridManager");
                if (gm == null || (int)R.SCall(gm, "GetActiveCount") == 0)
                {
                    return null;
                }
                return R.SCall(gm, "GetActive", 0) as Component;
            }
        }

        private static object Index(Cell c)
        {
            return Activator.CreateInstance(R.Need("GridIndex"), new object[] { c.X, 0, c.Z });
        }

        private static Cell CellOfIndex(object index)
        {
            return new Cell((int)R.Get(index, "X"), (int)R.Get(index, "Z"));
        }

        public Vector3 CellSize
        {
            get
            {
                Vector3 a = PosOf(new Cell(0, 0), 0f);
                Vector3 b = PosOf(new Cell(1, 1), 0f);
                return new Vector3(Mathf.Abs(b.x - a.x), 0f, Mathf.Abs(b.z - a.z));
            }
        }

        public Cell CellOf(Vector3 position)
        {
            return CellOfIndex(R.Call(Grid, "GetUnclampedGridLocationFromPos", position));
        }

        public Vector3 PosOf(Cell cell, float y)
        {
            Vector3 p = (Vector3)R.Call(Grid, "GetPosFromGridLocation", Index(cell));
            return new Vector3(p.x, y, p.z);
        }

        public GameObject Occupant(Cell cell)
        {
            return R.Call(Grid, "GetGridOccupant", Index(cell)) as GameObject;
        }

        public List<GameObject> Stations()
        {
            List<GameObject> list = new List<GameObject>();
            Type sgl = R.T("StaticGridLocation");
            Component grid = Grid;
            if (sgl == null || grid == null)
            {
                return list;
            }
            foreach (UnityEngine.Object o in UnityEngine.Object.FindObjectsOfType(sgl))
            {
                Component c = (Component)o;
                if (c.gameObject.activeInHierarchy && R.Get(c, "m_gridManager") as Component == grid)
                {
                    list.Add(c.gameObject);
                }
            }
            list.Sort((a, b) =>
            {
                Cell ca = CellOfStation(a);
                Cell cb = CellOfStation(b);
                int d = ca.Z != cb.Z ? ca.Z.CompareTo(cb.Z) : ca.X.CompareTo(cb.X);
                return d != 0 ? d : string.CompareOrdinal(a.name, b.name);
            });
            return list;
        }

        public Cell CellOfStation(GameObject station)
        {
            Component sgl = station == null ? null : station.GetComponent(R.Need("StaticGridLocation"));
            if (sgl == null)
            {
                throw new ArgumentException((station == null ? "null" : station.name) + " is not a grid station");
            }
            object index = R.Get(sgl, "m_gridIndex");
            return R.Get(sgl, "m_gridManager") == null ? CellOf(station.transform.position) : CellOfIndex(index);
        }

        public void MoveStation(GameObject station, Cell cell, bool onGrid)
        {
            Component sgl = station == null ? null : station.GetComponent(R.Need("StaticGridLocation"));
            if (sgl == null)
            {
                throw new ArgumentException((station == null ? "null" : station.name) + " is not a grid station");
            }
            Component grid = R.Get(sgl, "m_gridManager") as Component ?? Grid;
            object old = R.Get(sgl, "m_gridIndex");
            if (grid != null && R.Get(sgl, "m_gridManager") != null && R.Call(grid, "GetGridOccupant", old) as GameObject == station)
            {
                R.Call(grid, "DeoccupyGrid", old);
            }
            if (!onGrid)
            {
                return;
            }
            GameObject there = Occupant(cell);
            if (there != null && there != station)
            {
                throw new InvalidOperationException("cell " + cell + " has " + there.name);
            }
            Vector3 to = PosOf(cell, station.transform.position.y);
            station.transform.position = to;
            object index = Index(cell);
            R.Set(sgl, "m_gridManager", grid);
            R.Set(sgl, "m_gridIndex", index);
            R.Call(grid, "OccupyGrid", station, index);
        }

        public float RoundTime
        {
            get
            {
                Component f = Flow;
                object timer = f == null ? null : R.Get(f, "RoundTimer");
                return timer == null ? 0f : (float)R.Get(timer, "TimeElapsed");
            }
        }

        private Component Flow
        {
            get
            {
                string now = UnityEngine.SceneManagement.SceneManager.GetActiveScene().name;
                if (scene != now)
                {
                    Reset();
                    scene = now;
                }
                if (flow == null)
                {
                    Type t = R.T("ClientKitchenFlowControllerBase");
                    flow = t == null ? null : UnityEngine.Object.FindObjectOfType(t) as Component;
                }
                return flow;
            }
        }

        public float TimeLimit
        {
            get
            {
                Component f = Flow;
                if (timeLimit < 0f)
                {
                    object config = R.SCall(R.Need("GameUtils"), "GetLevelConfig");
                    MethodInfo m = config == null ? null : AccessTools.Method(config.GetType(), "GetTimeLimit");
                    timeLimit = m == null ? 0f : (float)m.Invoke(config, null);
                }
                return timeLimit;
            }
        }

        public Camera Camera
        {
            get
            {
                Camera best = null;
                foreach (Camera c in Camera.allCameras)
                {
                    if (!c.enabled || c.targetTexture != null || (c.cullingMask & 1) == 0 || c.orthographic)
                    {
                        continue;
                    }
                    if (best == null || c.depth < best.depth)
                    {
                        best = c;
                    }
                }
                return best ?? Camera.main;
            }
        }

        public bool IsHost
        {
            get { return ContentCooker.IsServer(); }
        }

        public GameObject ItemOn(GameObject station)
        {
            Component c = station == null ? null : station.GetComponent(R.Need("ClientAttachStation"));
            return c == null ? null : R.Call(c, "InspectItem") as GameObject;
        }

        public bool TakeAway(GameObject item)
        {
            if (item == null || !IsHost || item.GetComponent(R.Need("ServerPhysicalAttachment")) == null)
            {
                return false;
            }
            for (Transform t = item.transform.parent; t != null; t = t.parent)
            {
                if (t.GetComponent(R.Need("PlayerControls")) != null)
                {
                    return false;
                }
                Component server = t.GetComponent(R.Need("ServerAttachStation"));
                if (server != null)
                {
                    if (R.Call(server, "InspectItem") as GameObject != item)
                    {
                        return false;
                    }
                    R.Call(server, "TakeItem");
                    break;
                }
            }
            R.SCall(R.Need("ServerPlayerRespawnManager"), "KillOrRespawn", item, null);
            return true;
        }

        public bool IsLocal(GameObject chef)
        {
            Component id = chef == null ? null : chef.GetComponent(R.Need("PlayerIDProvider"));
            return id != null && (bool)R.Call(id, "IsLocallyControlled");
        }

        public bool Shove(GameObject chef, Vector3 velocity, float seconds)
        {
            if (!IsLocal(chef))
            {
                return false;
            }
            Behaviour impl = chef.GetComponent(R.Need("ClientPlayerControlsImpl_Default")) as Behaviour;
            if (impl != null && impl.enabled)
            {
                R.Call(impl, "ApplyImpact", new Vector2(velocity.x, velocity.z), seconds);
                return true;
            }
            Rigidbody rb = chef.GetComponent<Rigidbody>();
            if (rb == null)
            {
                return false;
            }
            rb.velocity = new Vector3(velocity.x, rb.velocity.y, velocity.z);
            return true;
        }

        public bool ClearCell(Cell cell, Vector3 axis, float speed)
        {
            Sides sides = new Sides(this, cell, axis);
            bool clear = true;
            foreach (Component c in ContentMovement.Chefs())
            {
                GameObject chef = c.gameObject;
                if (!chef.activeInHierarchy || !IsLocal(chef) || CellOf(chef.transform.position) != cell)
                {
                    continue;
                }
                clear = false;
                Vector3 off = chef.transform.position - sides.Centre;
                int side = Kitchen.PushSide(off.x * sides.Dir.x + off.z * sides.Dir.z, sides.PlusFree, sides.MinusFree);
                Shove(chef, sides.Dir * side * speed, 0.2f);
            }
            SweepItems(cell, sides);
            return clear;
        }

        public int ClearItems(Cell cell, Vector3 axis)
        {
            return SweepItems(cell, new Sides(this, cell, axis));
        }

        private int SweepItems(Cell cell, Sides sides)
        {
            if (!IsHost || !SweepDue(cell))
            {
                return 0;
            }
            int moved = 0;
            foreach (GameObject item in LooseItemsIn(cell))
            {
                Vector3 off = item.transform.position - sides.Centre;
                int side = Kitchen.PushSide(off.x * sides.Dir.x + off.z * sides.Dir.z, sides.PlusFree, sides.MinusFree);
                Cell? to = side > 0 && sides.PlusFree ? sides.Plus : (side < 0 && sides.MinusFree ? sides.Minus : Kitchen.Nearest(cell, Walkable, 6));
                if (to.HasValue)
                {
                    Drop(item, to.Value);
                    moved++;
                }
            }
            return moved;
        }

        private sealed class Sides
        {
            internal readonly Vector3 Dir;
            internal readonly Vector3 Centre;
            internal readonly Cell Plus;
            internal readonly Cell Minus;
            private readonly ContentKitchenApi api;
            private bool known;
            private bool plusFree;
            private bool minusFree;

            internal Sides(ContentKitchenApi api, Cell cell, Vector3 axis)
            {
                Vector3 dir = new Vector3(axis.x, 0f, axis.z);
                if (dir.sqrMagnitude < 1e-6f)
                {
                    throw new ArgumentException("the axis must point somewhere along the floor");
                }
                dir.Normalize();
                this.api = api;
                Dir = dir;
                Centre = api.PosOf(cell, 0f);
                Vector3 size = api.CellSize;
                float step = Mathf.Abs(dir.x) > Mathf.Abs(dir.z) ? size.x : size.z;
                Plus = api.CellOf(Centre + dir * step);
                Minus = api.CellOf(Centre - dir * step);
            }

            internal bool PlusFree
            {
                get
                {
                    Learn();
                    return plusFree;
                }
            }

            internal bool MinusFree
            {
                get
                {
                    Learn();
                    return minusFree;
                }
            }

            private void Learn()
            {
                if (!known)
                {
                    known = true;
                    plusFree = api.Walkable(Plus);
                    minusFree = api.Walkable(Minus);
                }
            }
        }

        private const float SweepEvery = 0.2f;
        private readonly Dictionary<Cell, float> swept = new Dictionary<Cell, float>();

        private bool SweepDue(Cell cell)
        {
            float now = Time.realtimeSinceStartup;
            float last;
            if (swept.TryGetValue(cell, out last) && now >= last && now - last < SweepEvery)
            {
                return false;
            }
            swept[cell] = now;
            return true;
        }

        private void Drop(GameObject item, Cell cell)
        {
            Rigidbody rb = item.GetComponentInParent<Rigidbody>();
            Transform body = rb != null ? rb.transform : item.transform;
            Vector3 centre = PosOf(cell, 0f);
            Vector3 to = body.position + new Vector3(centre.x - item.transform.position.x, 0f, centre.z - item.transform.position.z);
            to.y = Mathf.Max(to.y, 0.4f);
            if (rb != null)
            {
                rb.position = to;
                rb.velocity = Vector3.zero;
            }
            body.position = to;
        }

        private List<GameObject> LooseItemsIn(Cell cell)
        {
            List<GameObject> found = new List<GameObject>();
            Type attachment = R.T("ServerPhysicalAttachment");
            if (attachment == null)
            {
                return found;
            }
            Vector3 centre = PosOf(cell, 0.6f);
            Vector3 half = CellSize * 0.48f;
            half.y = 0.8f;
            foreach (Collider col in Physics.OverlapBox(centre, half))
            {
                Component a = col.GetComponentInParent(attachment);
                if (a != null && !found.Contains(a.gameObject) && !(bool)R.Call(a, "IsAttached"))
                {
                    found.Add(a.gameObject);
                }
            }
            return found;
        }

        private int solidMask = -1;
        private int floorMask = -1;
        private int probeMask = ~0;

        public bool Walkable(Cell cell)
        {
            Vector3 size = CellSize;
            Vector3 centre = PosOf(cell, 0f);
            if (CellOf(centre) != cell || Occupant(cell) != null)
            {
                return false;
            }
            if (solidMask == -1)
            {
                solidMask = SolidMask();
            }
            if (floorMask == -1)
            {
                floorMask = LayerMask.GetMask("Ground", "SlopedGround");
                probeMask = ~LayerMask.GetMask("Players", "Attachments");
            }
            RaycastHit hit;
            if (!Physics.Raycast(centre + Vector3.up * 3f, Vector3.down, out hit, 6f, probeMask, QueryTriggerInteraction.Ignore) || hit.point.y > 1.2f)
            {
                return false;
            }
            RaycastHit floor = default(RaycastHit);
            if (floorMask != 0 && !Physics.Raycast(centre + Vector3.up * 3f, Vector3.down, out floor, 6f, floorMask, QueryTriggerInteraction.Ignore))
            {
                return false;
            }
            float ground = floorMask != 0 ? floor.point.y : hit.point.y;
            Vector3 half = new Vector3(size.x * 0.3f, 0.45f, size.z * 0.3f);
            return !Physics.CheckBox(new Vector3(centre.x, ground + 0.6f, centre.z), half, Quaternion.identity, solidMask, QueryTriggerInteraction.Ignore);
        }

        private static int SolidMask()
        {
            int players = LayerMask.NameToLayer("Players");
            int mask = 0;
            for (int l = 0; l < 32; l++)
            {
                string name = LayerMask.LayerToName(l);
                if (l == players || (players >= 0 && Physics.GetIgnoreLayerCollision(players, l)))
                {
                    continue;
                }
                if (name == "Ground" || name == "SlopedGround" || name == "Attachments" || name == "KillPlane" || name == "Default")
                {
                    continue;
                }
                mask |= 1 << l;
            }
            return mask;
        }

        public bool Pressed(GameObject chef, ChefButton button)
        {
            if (!IsLocal(chef))
            {
                return false;
            }
            Component controls = chef.GetComponent(R.Need("PlayerControls"));
            object scheme = controls == null ? null : R.Get(controls, "ControlScheme");
            if (scheme == null)
            {
                return false;
            }
            string field = button == ChefButton.PickUp ? "m_pickupButton" : button == ChefButton.Use ? "m_worksurfaceUseButton" : "m_dashButton";
            object b = R.Get(scheme, field);
            return b != null && (bool)R.Call(b, "JustPressed");
        }

        private UnityEngine.Object audio;
        private HashSet<string> sounds;
        private MethodInfo trigger;
        private readonly HashSet<string> missing = new HashSet<string>(StringComparer.Ordinal);

        public bool PlaySound(string name)
        {
            Type tags = R.Need("GameOneShotAudioTag");
            if (string.IsNullOrEmpty(name) || !Enum.IsDefined(tags, name))
            {
                throw new ArgumentException("the game has no sound " + name + "; Kitchen.Sounds lists the ones this kitchen has");
            }
            if (!LoadSounds() || !sounds.Contains(name) || trigger == null)
            {
                if (missing.Add(name))
                {
                    ContentRuntime.Log.Warn("content: the game has no recording for the sound " + name + " in this kitchen");
                }
                return false;
            }
            trigger.Invoke(audio, new object[] { Enum.Parse(tags, name), 0 });
            return true;
        }

        private bool LoadSounds()
        {
            Type manager = R.T("AudioManager");
            Type tags = R.T("GameOneShotAudioTag");
            if (manager == null || tags == null)
            {
                return false;
            }
            if (audio == null)
            {
                audio = UnityEngine.Object.FindObjectOfType(manager);
                sounds = null;
                if (audio == null)
                {
                    return false;
                }
            }
            if (sounds == null)
            {
                sounds = new HashSet<string>(StringComparer.Ordinal);
                foreach (object dir in R.List(R.Get(audio, "m_audioDirectories")))
                {
                    foreach (object entry in R.List(dir == null ? null : R.Get(dir, "OneShotAudio")))
                    {
                        sounds.Add(R.Get(entry, "Tag").ToString());
                    }
                }
                trigger = manager.GetMethod("TriggerAudio", new[] { tags, typeof(int) });
            }
            return true;
        }

        public List<string> Sounds()
        {
            List<string> list = new List<string>();
            if (LoadSounds())
            {
                list.AddRange(sounds);
                list.Sort(StringComparer.Ordinal);
            }
            return list;
        }
    }
}
