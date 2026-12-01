using System.Collections.Generic;
using System.IO;
using Swofty.Maps;
using Swofty.Overcooked2.Content;
using UnityEngine;

namespace SkyWorks
{
    internal sealed class Parrot
    {
        private const float Size = 2.6f;
        private const float FlyTime = 1.4f;

        private sealed class Seg
        {
            internal float T0;
            internal float T1;
            internal bool Fly;
            internal Vector3 From;
            internal Vector3 To;
            internal string Clip;
            internal float Yaw;
            internal float Height;
            internal Route Route;
            internal string Note;
        }

        private readonly Works works;
        private readonly Rig rig;
        private readonly List<Seg> segs = new List<Seg>();
        private readonly Vector3 home;
        private int current = -1;
        private string playing;

        internal Parrot(Works works, GameObject perch, Cell cell)
        {
            this.works = works;
            string art = Path.Combine(works.Ctx.Directory, "art");
            string png = Path.Combine(art, "atlas.png");
            rig = Rig.Create("Polly", null)
                .Part("body", Path.Combine(art, "parrot-body.obj"), png, null, new Vector3(0f, 0.31f, 0f))
                .Part("head", Path.Combine(art, "parrot-head.obj"), png, "body", new Vector3(0f, 0.06f, 0.03f))
                .Part("wingL", Path.Combine(art, "parrot-wing.obj"), png, "body", new Vector3(-0.085f, -0.02f, 0.0f), Vector3.zero, 0.7f)
                .Part("wingR", Path.Combine(art, "parrot-wing.obj"), png, "body", new Vector3(0.085f, -0.02f, 0.0f), Vector3.zero, 0.7f)
                .Part("tail", Path.Combine(art, "parrot-tail.obj"), png, "body", new Vector3(0f, -0.2f, -0.07f))
                .Part("footL", Path.Combine(art, "parrot-foot.obj"), png, null, new Vector3(-0.04f, 0.07f, 0f))
                .Part("footR", Path.Combine(art, "parrot-foot.obj"), png, null, new Vector3(0.04f, 0.07f, 0f));
            rig.Root.transform.localScale = Vector3.one * Size;
            rig.Clip("perch", 2.4f)
                .Swing("body", AnimationChannel.OffsetY, 0.008f, 0f, 2f)
                .Swing("head", AnimationChannel.Yaw, 28f, 0f, 1f)
                .Swing("head", AnimationChannel.Roll, 10f, 0.25f, 1f)
                .Swing("tail", AnimationChannel.Pitch, 6f, 0f, 2f)
                .Swing("wingL", AnimationChannel.Roll, 3f, 0f, 2f)
                .Swing("wingR", AnimationChannel.Roll, -3f, 0f, 2f);
            rig.Clip("fly", 0.34f)
                .Key("body", 0f, AnimationChannel.Pitch, 24f)
                .Swing("wingL", AnimationChannel.Roll, 62f, 0f, 1f)
                .Swing("wingR", AnimationChannel.Roll, -62f, 0f, 1f)
                .Swing("body", AnimationChannel.OffsetY, 0.03f, 0.25f, 1f)
                .Key("tail", 0f, AnimationChannel.Pitch, -20f)
                .Key("footL", 0f, AnimationChannel.Pitch, 60f)
                .Key("footR", 0f, AnimationChannel.Pitch, 60f);
            rig.Clip("squawk", 0.8f)
                .Key("head", 0f, AnimationChannel.Pitch, -30f)
                .Swing("head", AnimationChannel.Pitch, 12f, 0f, 2f)
                .Swing("wingL", AnimationChannel.Roll, 40f, 0f, 2f)
                .Swing("wingR", AnimationChannel.Roll, -40f, 0f, 2f)
                .Swing("body", AnimationChannel.OffsetY, 0.03f, 0f, 2f)
                .Swing("tail", AnimationChannel.Yaw, 18f, 0f, 2f);
            rig.Clip("alarm", 0.5f)
                .Key("head", 0f, AnimationChannel.Pitch, -35f)
                .Swing("head", AnimationChannel.Yaw, 35f, 0f, 2f)
                .Swing("wingL", AnimationChannel.Roll, 55f, 0f, 2f)
                .Swing("wingR", AnimationChannel.Roll, -55f, 0f, 2f)
                .Swing("body", AnimationChannel.OffsetY, 0.06f, 0f, 2f)
                .Swing("body", AnimationChannel.Roll, 10f, 0f, 1f);
            home = perch.transform.position + new Vector3(0.12f, 1.36f, 0f);
            Build();
            rig.Root.transform.position = home;
            rig.Play("perch", 0f);
            works.Ctx.Log.Info("Polly the parrot lives on the perch at " + cell + "; " + segs.Count + " moves planned");
        }

        private Seg Add(float t0, float t1, bool fly, Vector3 from, Vector3 to, string clip, float yaw, float height, string note)
        {
            Seg s = new Seg { T0 = t0, T1 = t1, Fly = fly, From = from, To = to, Clip = clip, Yaw = yaw, Height = height, Note = note };
            if (fly)
            {
                s.Route = new Route(from).Hop(to, height);
            }
            segs.Add(s);
            return s;
        }

        private void Build()
        {
            Weather w = works.Weather;
            List<KeyValuePair<float, int>> events = new List<KeyValuePair<float, int>>();
            foreach (float g in w.GustTimes)
            {
                events.Add(new KeyValuePair<float, int>(g - 4.6f, -1));
            }
            for (int i = 0; i < w.StrikeTimes.Count && i < w.StrikeStations.Count; i++)
            {
                events.Add(new KeyValuePair<float, int>(w.StrikeTimes[i] - Sky.Warning - FlyTime, i));
            }
            events.Sort((a, b) => a.Key.CompareTo(b.Key));
            float free = 0f;
            Add(0f, 0f, false, home, home, "perch", 180f, 0f, "perch");
            for (int e = 0; e < events.Count; e++)
            {
                float start = events[e].Key;
                if (start < free + 0.5f)
                {
                    continue;
                }
                int strike = events[e].Value;
                Add(free, start, false, home, home, "perch", 180f, 0f, "perch");
                if (strike < 0)
                {
                    float gust = start + 4.6f;
                    int k = Mathf.RoundToInt((gust - Sky.FirstGust) / Sky.GustEvery);
                    int dir = w.Direction(k);
                    Vector3 look = w.HasVane ? w.VaneTop : home + new Vector3(0f, 0.25f, 0f);
                    Add(start, start + FlyTime, true, home, look, "fly", 0f, 1.2f, "to the lookout");
                    Add(start + FlyTime, gust + 1.0f, false, look, look, "squawk", dir > 0 ? 90f : -90f, 0f, "gust warning");
                    Add(gust + 1.0f, gust + 3.6f, false, look, look, "perch", 180f, 0f, "riding the gust");
                    Add(gust + 3.6f, gust + 3.6f + FlyTime, true, look, home, "fly", 0f, 1.0f, "home");
                    free = gust + 3.6f + FlyTime;
                }
                else
                {
                    float hit = w.StrikeTimes[strike];
                    GameObject st = w.StrikeStations[strike];
                    Vector3 target = Kitchen.PosOf(w.StrikeCells[strike], st != null ? Works.TopOf(st) : 1f) + new Vector3(0f, 0.02f, -0.12f);
                    Add(start, start + FlyTime, true, home, target, "fly", 0f, 1.6f, "to strike " + strike + " at " + w.StrikeCells[strike]);
                    Add(start + FlyTime, hit - 0.45f, false, target, target, "alarm", 180f, 0f, "warning of strike " + strike);
                    Add(hit - 0.45f, hit - 0.45f + FlyTime, true, target, home, "fly", 0f, 2.4f, "fleeing strike " + strike);
                    free = hit - 0.45f + FlyTime;
                }
            }
            Add(free, 99999f, false, home, home, "perch", 180f, 0f, "perch");
            segs.RemoveAt(0);
        }

        internal void Update(float t)
        {
            int i = current < 0 ? 0 : current;
            if (i >= segs.Count || segs[i].T0 > t)
            {
                i = 0;
            }
            while (i < segs.Count - 1 && t >= segs[i].T1)
            {
                i++;
            }
            Seg s = segs[i];
            if (i != current)
            {
                current = i;
                if (s.Clip == "squawk" || s.Clip == "alarm")
                {
                    works.Sound("Gull", "UIPop");
                }
                works.Ctx.Log.Info("Polly: " + s.Note + " at " + t.ToString("0.0"));
            }
            Transform root = rig.Root.transform;
            if (s.Fly)
            {
                float u = Ease.InOut((t - s.T0) / Mathf.Max(0.01f, s.T1 - s.T0));
                float d = u * s.Route.Length;
                root.position = s.Route.At(d);
                Vector3 h = s.Route.HeadingAt(d);
                if (h.sqrMagnitude > 0.001f)
                {
                    root.rotation = Quaternion.Slerp(root.rotation, Quaternion.LookRotation(h), Time.deltaTime * 10f);
                }
            }
            else
            {
                root.position = s.To;
                root.rotation = Quaternion.Slerp(root.rotation, Quaternion.Euler(0f, s.Yaw, 0f), Time.deltaTime * 6f);
            }
            if (playing != s.Clip)
            {
                playing = s.Clip;
                rig.Play(s.Clip, 0.2f);
            }
        }

        internal bool OnCounter(float t, out Vector3 at)
        {
            at = rig.Root.transform.position;
            return current >= 0 && current < segs.Count && segs[current].Clip == "alarm";
        }
    }
}
