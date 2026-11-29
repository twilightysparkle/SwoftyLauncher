using System;
using System.Collections.Generic;
using UnityEngine;

namespace Swofty.Overcooked2.Content
{
    /// <summary>
    /// A model made of parts that move against each other: a creature with legs and a tail, a gate on chains, a cart
    /// with wheels. Each part is a mesh with its pivot at the OBJ's origin, hung on the root or on another part.
    /// Clips key the parts' offsets, turns and scale over time; the rig plays one clip at a time and cross-fades
    /// between them, or a gimmick poses it at an exact time with <see cref="Sample"/>.
    /// </summary>
    public sealed class Rig
    {
        private readonly Dictionary<string, RigPart> parts = new Dictionary<string, RigPart>(StringComparer.Ordinal);
        private readonly List<RigPart> order = new List<RigPart>();
        private readonly Dictionary<string, RigClip> clips = new Dictionary<string, RigClip>(StringComparer.Ordinal);
        private RigClip current;
        private RigClip previous;
        private float time;
        private float previousTime;
        private float fade;
        private float fadeLength;
        private bool manual;

        private Rig(GameObject root)
        {
            Root = root;
            Speed = 1f;
        }

        /// <summary>A new, empty rig: an active GameObject named <paramref name="name"/> under <paramref name="parent"/>.</summary>
        public static Rig Create(string name, Transform parent = null)
        {
            GameObject root = new GameObject(name);
            if (parent != null)
            {
                root.transform.SetParent(parent, false);
            }
            Rig rig = new Rig(root);
            root.AddComponent<RigPlayer>().Rig = rig;
            return rig;
        }

        /// <summary>The rig's own GameObject. Move and turn it to place the whole model.</summary>
        public GameObject Root { get; private set; }

        /// <summary>How fast the playing clip runs: 1 is its own speed.</summary>
        public float Speed { get; set; }

        /// <summary>The clip playing, or null.</summary>
        public string Playing
        {
            get { return current == null ? null : current.Name; }
        }

        /// <summary>Seconds into the playing clip.</summary>
        public float Time
        {
            get { return time; }
        }

        /// <summary>The part's Transform.</summary>
        public Transform this[string part]
        {
            get { return Find(part).Transform; }
        }

        /// <summary>
        /// Adds a part drawn with an OBJ and a PNG from the addon folder (absolute paths, as <see cref="Assets"/> takes).
        /// <paramref name="attachTo"/> is the part it hangs on (the root when null); <paramref name="at"/> and
        /// <paramref name="euler"/> place its pivot there.
        /// </summary>
        public Rig Part(string part, string objPath, string pngPath, string attachTo = null, Vector3 at = default(Vector3), Vector3 euler = default(Vector3), float scale = 1f)
        {
            Material material = Assets.Material(pngPath == null ? null : Assets.Texture(pngPath));
            return Part(part, Assets.Mesh(objPath), material, attachTo, at, euler, scale);
        }

        /// <summary>Adds a part drawn with a mesh and a material.</summary>
        public Rig Part(string part, Mesh mesh, Material material, string attachTo = null, Vector3 at = default(Vector3), Vector3 euler = default(Vector3), float scale = 1f)
        {
            GameObject go = new GameObject(part);
            if (mesh != null)
            {
                go.AddComponent<MeshFilter>().sharedMesh = mesh;
                go.AddComponent<MeshRenderer>().sharedMaterial = material;
            }
            return Part(part, go, attachTo, at, euler, scale);
        }

        /// <summary>Adds a GameObject the addon built itself as a part (an empty one is a joint other parts hang on).</summary>
        public Rig Part(string part, GameObject model, string attachTo = null, Vector3 at = default(Vector3), Vector3 euler = default(Vector3), float scale = 1f)
        {
            RigNames.Check(part, "part");
            if (parts.ContainsKey(part))
            {
                throw new ArgumentException("the rig " + Root.name + " already has a part " + part);
            }
            if (model == null)
            {
                throw new ArgumentNullException("model");
            }
            Transform parent = attachTo == null ? Root.transform : Find(attachTo).Transform;
            model.name = part;
            model.layer = Root.layer;
            model.transform.SetParent(parent, false);
            model.transform.localPosition = at;
            model.transform.localRotation = Quaternion.Euler(euler);
            model.transform.localScale = Vector3.one * scale;
            RigPart p = new RigPart(part, model.transform, at, euler, scale);
            parts[part] = p;
            order.Add(p);
            return this;
        }

        /// <summary>
        /// A clip of <paramref name="length"/> seconds. A looping clip wraps its keys round, so its last key eases back
        /// into its first; a clip that doesn't loop holds its last pose.
        /// </summary>
        public RigClip Clip(string name, float length, bool loop = true)
        {
            RigNames.Check(name, "clip");
            if (clips.ContainsKey(name))
            {
                throw new ArgumentException("the rig " + Root.name + " already has a clip " + name);
            }
            RigClip clip = new RigClip(name, length, loop);
            clips[name] = clip;
            return clip;
        }

        /// <summary>
        /// Plays a clip from its start, cross-fading from the pose before over <paramref name="fade"/> seconds. Playing
        /// the clip that is already playing changes only its speed.
        /// </summary>
        public void Play(string clip, float fade = 0.15f, float speed = 1f)
        {
            RigClip next = FindClip(clip);
            Speed = speed;
            if (next == current && !manual)
            {
                return;
            }
            manual = false;
            previous = current;
            previousTime = time;
            current = next;
            time = 0f;
            fadeLength = Mathf.Max(0f, fade);
            this.fade = 0f;
            Apply();
        }

        /// <summary>
        /// Poses the rig at <paramref name="seconds"/> into a clip, at once and without fading, and stops it playing by
        /// itself: for machines a gimmick drives from the round clock, so every machine shows the same pose.
        /// </summary>
        public void Sample(string clip, float seconds)
        {
            manual = true;
            previous = null;
            current = FindClip(clip);
            time = seconds;
            fadeLength = 0f;
            Apply();
        }

        internal void Tick(float delta)
        {
            if (current == null || manual)
            {
                return;
            }
            time += delta * Speed;
            previousTime += delta * Speed;
            fade += delta;
            Apply();
        }

        private void Apply()
        {
            float w = previous == null || fadeLength <= 0f ? 1f : Mathf.Clamp01(fade / fadeLength);
            if (w >= 1f)
            {
                previous = null;
            }
            foreach (RigPart p in order)
            {
                float[] now = Pose(current, p.Name, time);
                if (previous != null)
                {
                    float[] before = Pose(previous, p.Name, previousTime);
                    for (int c = 0; c < now.Length; c++)
                    {
                        now[c] = before[c] + (now[c] - before[c]) * RigClip.Smooth(w);
                    }
                }
                p.Transform.localPosition = p.At + new Vector3(now[0], now[1], now[2]);
                p.Transform.localRotation = Quaternion.Euler(p.Euler) * Quaternion.Euler(now[3], now[4], now[5]);
                p.Transform.localScale = new Vector3(p.Scale * now[6], p.Scale * now[6] * now[7], p.Scale * now[6]);
            }
        }

        private static float[] Pose(RigClip clip, string part, float t)
        {
            float[] v = new float[RigClip.Channels];
            for (int c = 0; c < v.Length; c++)
            {
                v[c] = clip == null ? RigClip.Rest((AnimationChannel)c) : clip.Value(part, (AnimationChannel)c, t);
            }
            return v;
        }

        private RigPart Find(string part)
        {
            RigPart p;
            if (part == null || !parts.TryGetValue(part, out p))
            {
                throw new ArgumentException("the rig " + Root.name + " has no part " + part);
            }
            return p;
        }

        private RigClip FindClip(string name)
        {
            RigClip c;
            if (name == null || !clips.TryGetValue(name, out c))
            {
                throw new ArgumentException("the rig " + Root.name + " has no clip " + name);
            }
            return c;
        }

        private sealed class RigPart
        {
            internal readonly string Name;
            internal readonly Transform Transform;
            internal readonly Vector3 At;
            internal readonly Vector3 Euler;
            internal readonly float Scale;

            internal RigPart(string name, Transform transform, Vector3 at, Vector3 euler, float scale)
            {
                Name = name;
                Transform = transform;
                At = at;
                Euler = euler;
                Scale = scale;
            }
        }
    }

    /// <summary>
    /// One clip of a <see cref="Rig"/>: keys and swings on its parts' channels. A channel's value is its keyed value
    /// (eased from key to key), or its rest value without keys, plus its swings. Offsets are metres and turns degrees
    /// from the part's own place; Scale and ScaleY multiply it (1 is its size).
    /// </summary>
    public sealed class RigClip
    {
        internal const int Channels = 8;

        private readonly Dictionary<string, Track> tracks = new Dictionary<string, Track>(StringComparer.Ordinal);

        internal RigClip(string name, float length, bool loop)
        {
            if (float.IsNaN(length) || length < 0.05f || length > 120f)
            {
                throw new ArgumentException("a clip lasts 0.05 to 120 seconds, not " + length);
            }
            Name = name;
            Length = length;
            Loop = loop;
        }

        public string Name { get; private set; }

        public float Length { get; private set; }

        public bool Loop { get; private set; }

        /// <summary>At <paramref name="time"/> seconds the part's channel is <paramref name="value"/>.</summary>
        public RigClip Key(string part, float time, AnimationChannel channel, float value)
        {
            if (float.IsNaN(time) || time < 0f || time > Length)
            {
                throw new ArgumentException("key time " + time + " is outside the clip " + Name + " (0 to " + Length + ")");
            }
            if (float.IsNaN(value) || float.IsInfinity(value))
            {
                throw new ArgumentException("key value must be a number");
            }
            Get(part, channel).Keys.Add(new KeyValuePair<float, float>(time, value));
            Get(part, channel).Keys.Sort((a, b) => a.Key.CompareTo(b.Key));
            return this;
        }

        /// <summary>
        /// A sine on the part's channel: <paramref name="amplitude"/> either way, <paramref name="cycles"/> times over the
        /// clip, starting <paramref name="phase"/> of a cycle in (0 to 1). Whole cycles keep a looping clip seamless.
        /// </summary>
        public RigClip Swing(string part, AnimationChannel channel, float amplitude, float phase = 0f, float cycles = 1f)
        {
            if (float.IsNaN(amplitude) || float.IsNaN(phase) || float.IsNaN(cycles) || cycles <= 0f)
            {
                throw new ArgumentException("a swing needs a number amplitude and phase and cycles above 0");
            }
            Get(part, channel).Swings.Add(new float[] { amplitude, phase, cycles });
            return this;
        }

        /// <summary>The part's channel at <paramref name="time"/> seconds into the clip.</summary>
        public float Value(string part, AnimationChannel channel, float time)
        {
            Track track;
            if (!tracks.TryGetValue(Key(part, channel), out track))
            {
                return Rest(channel);
            }
            float t = Loop ? Wrap(time, Length) : Mathf.Clamp(time, 0f, Length);
            float v = track.Keys.Count == 0 ? Rest(channel) : Keyed(track.Keys, t);
            foreach (float[] s in track.Swings)
            {
                v += s[0] * (float)Math.Sin(2.0 * Math.PI * (s[2] * t / Length + s[1]));
            }
            return v;
        }

        internal static float Rest(AnimationChannel channel)
        {
            return channel == AnimationChannel.Scale || channel == AnimationChannel.ScaleY ? 1f : 0f;
        }

        internal static float Smooth(float t)
        {
            t = t < 0f ? 0f : (t > 1f ? 1f : t);
            return t * t * (3f - 2f * t);
        }

        private float Keyed(List<KeyValuePair<float, float>> keys, float t)
        {
            int n = keys.Count;
            if (n == 1)
            {
                return keys[0].Value;
            }
            for (int i = 0; i < n - 1; i++)
            {
                if (t >= keys[i].Key && t <= keys[i + 1].Key)
                {
                    return Between(keys[i], keys[i + 1], t);
                }
            }
            KeyValuePair<float, float> first = keys[0];
            KeyValuePair<float, float> last = keys[n - 1];
            if (!Loop)
            {
                return t < first.Key ? first.Value : last.Value;
            }
            KeyValuePair<float, float> wrapped = new KeyValuePair<float, float>(first.Key + Length, first.Value);
            return Between(last, wrapped, t < first.Key ? t + Length : t);
        }

        private static float Between(KeyValuePair<float, float> a, KeyValuePair<float, float> b, float t)
        {
            float span = b.Key - a.Key;
            float f = span <= 0f ? 1f : (t - a.Key) / span;
            return a.Value + (b.Value - a.Value) * Smooth(f);
        }

        private static float Wrap(float t, float length)
        {
            float r = t % length;
            return r < 0f ? r + length : r;
        }

        private Track Get(string part, AnimationChannel channel)
        {
            RigNames.Check(part, "part");
            if ((int)channel < 0 || (int)channel >= Channels)
            {
                throw new ArgumentException("no channel " + channel);
            }
            string key = Key(part, channel);
            Track t;
            if (!tracks.TryGetValue(key, out t))
            {
                t = new Track();
                tracks[key] = t;
            }
            return t;
        }

        private static string Key(string part, AnimationChannel channel)
        {
            return part + "|" + (int)channel;
        }

        private sealed class Track
        {
            internal readonly List<KeyValuePair<float, float>> Keys = new List<KeyValuePair<float, float>>();
            internal readonly List<float[]> Swings = new List<float[]>();
        }
    }

    internal static class RigNames
    {
        internal static void Check(string name, string what)
        {
            if (string.IsNullOrEmpty(name) || name.Length > 64)
            {
                throw new ArgumentException("a " + what + " name is 1 to 64 characters");
            }
        }
    }

    internal sealed class RigPlayer : MonoBehaviour
    {
        internal Rig Rig;

        private void LateUpdate()
        {
            if (Rig != null)
            {
                Rig.Tick(UnityEngine.Time.deltaTime);
            }
        }
    }
}
