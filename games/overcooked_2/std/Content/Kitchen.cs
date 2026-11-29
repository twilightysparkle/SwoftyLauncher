using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using UnityEngine;

namespace Swofty.Overcooked2.Content
{
    /// <summary>A cell of the kitchen grid: the square one counter takes.</summary>
    public struct Cell : IEquatable<Cell>
    {
        public readonly int X;
        public readonly int Z;

        public Cell(int x, int z)
        {
            X = x;
            Z = z;
        }

        public bool Equals(Cell other)
        {
            return X == other.X && Z == other.Z;
        }

        public override bool Equals(object obj)
        {
            return obj is Cell && Equals((Cell)obj);
        }

        public override int GetHashCode()
        {
            return (X * 397) ^ Z;
        }

        public static bool operator ==(Cell a, Cell b)
        {
            return a.Equals(b);
        }

        public static bool operator !=(Cell a, Cell b)
        {
            return !a.Equals(b);
        }

        public override string ToString()
        {
            return X + "," + Z;
        }
    }

    /// <summary>
    /// The kitchen being played, for gimmicks: its grid, its stations, the round clock and the camera. Everything
    /// reads the scene as it is now; outside a kitchen there is no grid and the lists are empty.
    /// </summary>
    public static class Kitchen
    {
        /// <summary>A kitchen with a grid is loaded.</summary>
        public static bool Active
        {
            get { return Backend != null && Backend.Active; }
        }

        /// <summary>The size of one cell in metres (x and z).</summary>
        public static Vector3 CellSize
        {
            get { return Need().CellSize; }
        }

        public static Cell CellOf(Vector3 position)
        {
            return Need().CellOf(position);
        }

        /// <summary>The middle of a cell at height <paramref name="y"/>.</summary>
        public static Vector3 PosOf(Cell cell, float y)
        {
            return Need().PosOf(cell, y);
        }

        /// <summary>The station the grid has in a cell, or null.</summary>
        public static GameObject Occupant(Cell cell)
        {
            return Need().Occupant(cell);
        }

        /// <summary>Every station on the grid, by cell (rows of z, then x), so every machine gets the same order.</summary>
        public static IList<GameObject> Stations
        {
            get { return new ReadOnlyCollection<GameObject>(Backend == null ? new List<GameObject>() : Backend.Stations()); }
        }

        /// <summary>The cell the grid has a station in.</summary>
        public static Cell CellOfStation(GameObject station)
        {
            return Need().CellOfStation(station);
        }

        /// <summary>
        /// Moves a station, with what is on it, to a cell and re-registers it there, so chefs can use it in its new
        /// place. The cell must be free. Stations the scene static-batched can't move; see <see cref="Movable"/>.
        /// </summary>
        public static void MoveStation(GameObject station, Cell cell)
        {
            Need().MoveStation(station, cell, true);
        }

        /// <summary>
        /// Takes a station off the grid while a gimmick moves it by hand (chefs can't use it meanwhile), and
        /// <see cref="PutOnGrid"/> puts it back in the cell under it.
        /// </summary>
        public static void TakeOffGrid(GameObject station)
        {
            Need().MoveStation(station, default(Cell), false);
        }

        public static void PutOnGrid(GameObject station)
        {
            Need().MoveStation(station, CellOf(station.transform.position), true);
        }

        /// <summary>False for objects baked into the scene's static batches: their meshes don't move with them.</summary>
        public static bool Movable(GameObject go)
        {
            foreach (Renderer r in go.GetComponentsInChildren<Renderer>(true))
            {
                if (r.enabled && r.isPartOfStaticBatch)
                {
                    return false;
                }
            }
            return true;
        }

        /// <summary>Seconds since the round's clock started, 0 before.</summary>
        public static float RoundTime
        {
            get { return Backend == null ? 0f : Backend.RoundTime; }
        }

        /// <summary>The level's time limit in seconds.</summary>
        public static float TimeLimit
        {
            get { return Need().TimeLimit; }
        }

        /// <summary>The camera that draws the kitchen.</summary>
        public static Camera Camera
        {
            get { return Need().Camera; }
        }

        /// <summary>
        /// This machine decides what happens to items: true offline and for the host of an online game. Only the host
        /// can <see cref="TakeAway"/> an item; guests see it go when the host's game tells theirs.
        /// </summary>
        public static bool IsHost
        {
            get { return Backend == null || Backend.IsHost; }
        }

        /// <summary>The item on a counter, station or crate (a plate, a pot, some food), or null.</summary>
        public static GameObject ItemOn(GameObject station)
        {
            return Need().ItemOn(station);
        }

        /// <summary>
        /// Takes an item away the way the bin does: off the counter it is on, then food is gone and plates, pots and
        /// pans come back where the game returns them. Host only (see <see cref="IsHost"/>): false on a guest, for an
        /// item a chef is holding, and for anything that isn't an item.
        /// </summary>
        public static bool TakeAway(GameObject item)
        {
            return Need().TakeAway(item);
        }

        /// <summary>This machine moves the chef: one of its players' chefs, the one being played or not.</summary>
        public static bool IsLocal(GameObject chef)
        {
            return Need().IsLocal(chef);
        }

        /// <summary>
        /// Knocks a chef this machine moves, like a thrown item does: it slides at <paramref name="velocity"/> (metres
        /// a second, sideways only) for <paramref name="seconds"/>, then its player has it back. False for other
        /// machines' chefs: run the same gimmick on every machine and each pushes its own.
        /// </summary>
        public static bool Shove(GameObject chef, Vector3 velocity, float seconds = 0.25f)
        {
            if (float.IsNaN(seconds) || seconds < 0.05f || seconds > 2f)
            {
                throw new ArgumentException("a shove lasts 0.05 to 2 seconds");
            }
            return Need().Shove(chef, velocity, seconds);
        }

        /// <summary>
        /// Pushes this machine's chefs out of a cell along <paramref name="axis"/>, each to the side it is nearer, or to
        /// the side a chef can stand in (see <see cref="Walkable"/>). On the host, loose items lying in the cell move to
        /// that side, or to the nearest cell a chef can reach. True once none of this machine's chefs stands in the
        /// cell: call it every frame while a gate or a moving station takes the cell, and make the cell solid only once
        /// it returns true. Each machine clears its own chefs.
        /// </summary>
        public static bool ClearCell(Cell cell, Vector3 axis, float speed = 5f)
        {
            return Need().ClearCell(cell, axis, speed);
        }

        /// <summary>
        /// Moves the loose items lying in a cell out along <paramref name="axis"/>, as <see cref="ClearCell"/> does, without
        /// pushing chefs: for a cell something will take soon, such as the dock a cart is on its way to. Host only, and at
        /// most five times a second for a cell. Returns the number of items it moved: 0 on a guest and between sweeps.
        /// </summary>
        public static int ClearItems(Cell cell, Vector3 axis)
        {
            return Need().ClearItems(cell, axis);
        }

        /// <summary>The chef's player pressed this button this frame. Only ever true for chefs this machine moves.</summary>
        public static bool Pressed(GameObject chef, ChefButton button)
        {
            return Need().Pressed(chef, button);
        }

        /// <summary>
        /// Plays one of the game's own sounds by name, such as "ShutterOpen" or "Chew". False when this kitchen has no
        /// recording for it (<see cref="Sounds"/> lists the ones it has); a name the game doesn't know throws. Sounds play
        /// on this machine: play them from the same event everywhere.
        /// </summary>
        public static bool PlaySound(string name)
        {
            return Need().PlaySound(name);
        }

        /// <summary>The sounds this kitchen has recordings for, the names <see cref="PlaySound"/> plays; empty outside a kitchen.</summary>
        public static IList<string> Sounds
        {
            get { return new ReadOnlyCollection<string>(Backend == null ? new List<string>() : Backend.Sounds()); }
        }

        /// <summary>
        /// A chef could stand in the cell: inside the kitchen, no station on it and nothing solid in the way (a wall, a
        /// blocking prop, a closed gate). Chefs and items in the cell don't count. False outside a kitchen.
        /// </summary>
        public static bool Walkable(Cell cell)
        {
            return Backend != null && Backend.Active && Backend.Walkable(cell);
        }

        internal static Cell? Nearest(Cell from, Func<Cell, bool> ok, int radius)
        {
            for (int d = 1; d <= radius; d++)
            {
                for (int dx = -d; dx <= d; dx++)
                {
                    int rest = d - Math.Abs(dx);
                    Cell a = new Cell(from.X + dx, from.Z + rest);
                    if (ok(a))
                    {
                        return a;
                    }
                    Cell b = new Cell(from.X + dx, from.Z - rest);
                    if (rest != 0 && ok(b))
                    {
                        return b;
                    }
                }
            }
            return null;
        }

        internal static int PushSide(float along, bool plusFree, bool minusFree)
        {
            if (plusFree != minusFree)
            {
                return plusFree ? 1 : -1;
            }
            return along >= 0f ? 1 : -1;
        }

        internal static IKitchenRuntime Backend;

        private static IKitchenRuntime Need()
        {
            if (Backend == null || !Backend.Active)
            {
                throw new InvalidOperationException("no kitchen is loaded");
            }
            return Backend;
        }
    }

    internal interface IKitchenRuntime
    {
        bool Active { get; }

        Vector3 CellSize { get; }

        Cell CellOf(Vector3 position);

        Vector3 PosOf(Cell cell, float y);

        GameObject Occupant(Cell cell);

        List<GameObject> Stations();

        Cell CellOfStation(GameObject station);

        void MoveStation(GameObject station, Cell cell, bool onGrid);

        float RoundTime { get; }

        float TimeLimit { get; }

        Camera Camera { get; }

        bool IsHost { get; }

        GameObject ItemOn(GameObject station);

        bool TakeAway(GameObject item);

        bool IsLocal(GameObject chef);

        bool Shove(GameObject chef, Vector3 velocity, float seconds);

        bool ClearCell(Cell cell, Vector3 axis, float speed);

        int ClearItems(Cell cell, Vector3 axis);

        bool Walkable(Cell cell);

        bool Pressed(GameObject chef, ChefButton button);

        bool PlaySound(string name);

        List<string> Sounds();
    }

    /// <summary>A chef's buttons, for <see cref="Kitchen.Pressed"/>.</summary>
    public enum ChefButton
    {
        /// <summary>Pick up and put down.</summary>
        PickUp,

        /// <summary>Chop, wash, throw.</summary>
        Use,

        Dash,
    }
}
