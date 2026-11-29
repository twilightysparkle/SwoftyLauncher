using System;
using System.Collections.Generic;
using UnityEngine;

namespace Swofty.Overcooked2.Content
{
    /// <summary>
    /// A path through the kitchen for something that walks, runs or rolls: straight legs between points, with hops
    /// where it jumps up or down. A gimmick works out how far along it a creature is from the round clock, so every
    /// machine puts it in the same place, and reads the position and heading there.
    /// </summary>
    public sealed class Route
    {
        private readonly List<Vector3> points = new List<Vector3>();
        private readonly List<float> lift = new List<float>();
        private readonly List<float> at = new List<float>();

        /// <summary>A route that starts at <paramref name="start"/>.</summary>
        public Route(Vector3 start)
        {
            points.Add(start);
            lift.Add(0f);
            at.Add(0f);
        }

        /// <summary>A route through the points, in order.</summary>
        public static Route Through(params Vector3[] path)
        {
            if (path == null || path.Length == 0)
            {
                throw new ArgumentException("a route needs a point");
            }
            Route r = new Route(path[0]);
            for (int i = 1; i < path.Length; i++)
            {
                r.To(path[i]);
            }
            return r;
        }

        /// <summary>Goes on in a straight line to <paramref name="point"/>.</summary>
        public Route To(Vector3 point)
        {
            return Add(point, 0f);
        }

        /// <summary>Goes on to <paramref name="point"/> in a jump that rises <paramref name="height"/> metres over the higher end.</summary>
        public Route Hop(Vector3 point, float height)
        {
            if (float.IsNaN(height) || height < 0f)
            {
                throw new ArgumentException("a hop's height is 0 or more");
            }
            return Add(point, height);
        }

        /// <summary>Every leg of this route, then of <paramref name="other"/> from its start (joined by a straight leg).</summary>
        public Route Then(Route other)
        {
            for (int i = 0; i < other.points.Count; i++)
            {
                Add(other.points[i], i == 0 ? 0f : other.lift[i]);
            }
            return this;
        }

        /// <summary>The same path the other way.</summary>
        public Route Reversed()
        {
            Route r = new Route(points[points.Count - 1]);
            for (int i = points.Count - 2; i >= 0; i--)
            {
                r.Add(points[i], lift[i + 1]);
            }
            return r;
        }

        /// <summary>Metres along the ground from start to end.</summary>
        public float Length
        {
            get { return at[at.Count - 1]; }
        }

        /// <summary>How many points it has.</summary>
        public int Count
        {
            get { return points.Count; }
        }

        public Vector3 this[int index]
        {
            get { return points[index]; }
        }

        /// <summary>Metres along the route to the point <paramref name="index"/>.</summary>
        public float DistanceTo(int index)
        {
            return at[index];
        }

        /// <summary>Where it is <paramref name="distance"/> metres along (held at the ends), hops included.</summary>
        public Vector3 At(float distance)
        {
            int i;
            float f;
            Leg(distance, out i, out f);
            if (i == 0)
            {
                return points[0];
            }
            Vector3 a = points[i - 1];
            Vector3 b = points[i];
            Vector3 p = new Vector3(a.x + (b.x - a.x) * f, a.y + (b.y - a.y) * f, a.z + (b.z - a.z) * f);
            if (lift[i] > 0f)
            {
                p.y += (lift[i] + Math.Abs(b.y - a.y) * 0.5f) * 4f * f * (1f - f);
            }
            return p;
        }

        /// <summary>The way it faces <paramref name="distance"/> metres along: flat, length 1 (the last leg's at the end).</summary>
        public Vector3 HeadingAt(float distance)
        {
            int i;
            float f;
            Leg(distance, out i, out f);
            for (int j = Math.Max(1, i); j < points.Count; j++)
            {
                Vector3 d = new Vector3(points[j].x - points[j - 1].x, 0f, points[j].z - points[j - 1].z);
                float m = (float)Math.Sqrt(d.x * d.x + d.z * d.z);
                if (m > 1e-4f)
                {
                    return new Vector3(d.x / m, 0f, d.z / m);
                }
            }
            for (int j = points.Count - 1; j >= 1; j--)
            {
                Vector3 d = new Vector3(points[j].x - points[j - 1].x, 0f, points[j].z - points[j - 1].z);
                float m = (float)Math.Sqrt(d.x * d.x + d.z * d.z);
                if (m > 1e-4f)
                {
                    return new Vector3(d.x / m, 0f, d.z / m);
                }
            }
            return new Vector3(0f, 0f, 1f);
        }

        /// <summary>True while it is in the air on a hop, <paramref name="distance"/> metres along.</summary>
        public bool Hopping(float distance)
        {
            int i;
            float f;
            Leg(distance, out i, out f);
            return i > 0 && lift[i] > 0f && f > 0f && f < 1f;
        }

        private Route Add(Vector3 point, float height)
        {
            Vector3 last = points[points.Count - 1];
            float dx = point.x - last.x;
            float dz = point.z - last.z;
            points.Add(point);
            lift.Add(height);
            at.Add(at[at.Count - 1] + (float)Math.Sqrt(dx * dx + dz * dz));
            return this;
        }

        private void Leg(float distance, out int index, out float fraction)
        {
            if (points.Count == 1 || float.IsNaN(distance) || distance <= 0f)
            {
                index = points.Count == 1 ? 0 : 1;
                fraction = 0f;
                return;
            }
            for (int i = 1; i < points.Count; i++)
            {
                if (distance <= at[i] || i == points.Count - 1)
                {
                    float span = at[i] - at[i - 1];
                    index = i;
                    fraction = span <= 1e-5f ? 1f : Math.Min(1f, (distance - at[i - 1]) / span);
                    return;
                }
            }
            index = points.Count - 1;
            fraction = 1f;
        }
    }
}
