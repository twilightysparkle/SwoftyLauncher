using System.Collections.Generic;
using Swofty.Maps;
using Swofty.Overcooked2.Content;
using UnityEngine;
using ContentApi = Swofty.Overcooked2.Content.Content;

namespace ClockworkWorks
{
    internal sealed class Cuckoo
    {
        private const float FaceScale = 1.5f;
        private const float Tilt = 26f;
        private const float FlyHeight = 1.05f;
        private const float Reach = 0.9f;
        private const float PerchSize = 1.5f;
        private const float FlightSize = 2.4f;

        private readonly Works works;
        private readonly Transform frame;
        private readonly Transform minute;
        private readonly Transform hour;
        private readonly Transform gearA;
        private readonly Transform gearB;
        private readonly Transform doorL;
        private readonly Transform doorR;
        private readonly Transform lane;
        private readonly List<Transform> chevrons = new List<Transform>();
        private const float ChevronYaw = 180f;
        private readonly Rig rig;
        private readonly Vector3 home;
        private readonly Vector3 perch;
        private readonly Vector3 outward;
        private readonly Vector3 laneStart;
        private readonly Vector3 laneEnd;
        private readonly int laneZ;
        private string clip;
        private int lastStrike = -1;
        private CuckooPhase lastPhase = CuckooPhase.Home;
        private int calls;

        internal Cuckoo(Works works, GameObject go, Cell cell)
        {
            this.works = works;
            Vector3 at = Kitchen.PosOf(cell, go.transform.position.y);
            float floor = Ground(at, go.transform.position.y);
            frame = new GameObject("Cuckoo clock").transform;
            frame.SetParent(works.transform, false);
            frame.position = new Vector3(at.x, floor + 1.95f, at.z + 0.3f);
            frame.rotation = Quaternion.Euler(Tilt, 0f, 0f);
            works.Part("Clock face", "clock-face", works.Opaque, frame, Vector3.zero, Vector3.zero, FaceScale);
            hour = works.Part("Hour hand", "hand-hour", works.Opaque, frame, new Vector3(0f, 0f, -0.17f), Vector3.zero, FaceScale);
            minute = works.Part("Minute hand", "hand-minute", works.Opaque, frame, new Vector3(0f, 0f, -0.22f), Vector3.zero, FaceScale);
            gearA = works.Part("Clock gear", "big-gear", works.Opaque, frame, new Vector3(-1.75f, -0.75f, 0.12f), Vector3.zero, 0.75f);
            gearB = works.Part("Clock gear", "big-gear", works.Opaque, frame, new Vector3(1.7f, 0.55f, 0.14f), Vector3.zero, 0.55f);
            Transform house = works.Part("Cuckoo house", "cuckoo-house", works.Opaque, frame, new Vector3(0f, FaceScale - 0.05f, 0.05f), new Vector3(-Tilt, 0f, 0f), 1f);
            doorL = works.Part("Door", "door", works.Opaque, house, new Vector3(-0.25f, 0.25f, -0.29f), Vector3.zero);
            doorR = works.Part("Door", "door", works.Opaque, house, new Vector3(0.25f, 0.25f, -0.29f), new Vector3(0f, 180f, 0f));
            Transform perchBar = works.Part("Perch", "perch", works.Opaque, house, new Vector3(0f, 0.25f, -0.3f), Vector3.zero);
            perchBar.localScale = new Vector3(1f, 1f, 1f);
            home = house.TransformPoint(new Vector3(0f, 0.32f, 0.0f));
            perch = house.TransformPoint(new Vector3(0f, 0.32f, -0.62f));
            outward = (perch - home);
            outward.y = 0f;
            outward = outward.normalized;
            laneZ = LaneRow(out int minX, out int maxX);
            Vector3 mid = Kitchen.PosOf(new Cell((minX + maxX) / 2, laneZ), 0f);
            float laneFloor = Ground(mid, 0f);
            laneStart = Kitchen.PosOf(new Cell(maxX, laneZ), laneFloor + FlyHeight) + Vector3.right * 0.9f;
            laneEnd = Kitchen.PosOf(new Cell(minX, laneZ), laneFloor + FlyHeight) + Vector3.left * 0.9f;
            lane = new GameObject("Cuckoo lane").transform;
            lane.SetParent(works.transform, false);
            for (float x = laneEnd.x + 0.9f; x <= laneStart.x - 0.6f; x += Kitchen.CellSize.x)
            {
                Transform c = works.Part("Chevron", "chevron", works.Opaque, lane, new Vector3(x, laneFloor + 0.02f, laneStart.z), new Vector3(0f, ChevronYaw, 0f), 1f);
                c.position = new Vector3(x, laneFloor + 0.02f, laneStart.z);
                chevrons.Add(c);
            }
            rig = Rig.Create("Cuckoo", works.transform);
            string art = System.IO.Path.Combine(works.Ctx.Directory, "art");
            rig.Part("body", works.Mesh("bird-body"), works.Opaque)
                .Part("head", works.Mesh("bird-head"), works.Opaque, "body", new Vector3(0f, -0.07f, -0.12f))
                .Part("beak-top", works.Mesh("beak-top"), works.Opaque, "head", new Vector3(0f, 0.13f, -0.12f))
                .Part("beak-bottom", works.Mesh("beak-bottom"), works.Opaque, "head", new Vector3(0f, 0.1f, -0.11f))
                .Part("wing-l", works.Mesh("wing"), works.Opaque, "body", new Vector3(-0.17f, -0.14f, 0.02f), new Vector3(0f, 180f, 0f))
                .Part("wing-r", works.Mesh("wing"), works.Opaque, "body", new Vector3(0.17f, -0.14f, 0.02f));
            rig.Clip("perch", 1.6f)
                .Swing("body", AnimationChannel.OffsetY, 0.015f, 0f, 1f)
                .Swing("head", AnimationChannel.Yaw, 10f, 0.2f, 1f);
            rig.Clip("call", 0.6f)
                .Key("beak-top", 0f, AnimationChannel.Pitch, 0f)
                .Key("beak-top", 0.15f, AnimationChannel.Pitch, -28f)
                .Key("beak-top", 0.4f, AnimationChannel.Pitch, 0f)
                .Key("beak-bottom", 0f, AnimationChannel.Pitch, 0f)
                .Key("beak-bottom", 0.15f, AnimationChannel.Pitch, 32f)
                .Key("beak-bottom", 0.4f, AnimationChannel.Pitch, 0f)
                .Key("head", 0f, AnimationChannel.Pitch, 0f)
                .Key("head", 0.15f, AnimationChannel.Pitch, -18f)
                .Key("head", 0.45f, AnimationChannel.Pitch, 0f)
                .Key("body", 0f, AnimationChannel.ScaleY, 1f)
                .Key("body", 0.15f, AnimationChannel.ScaleY, 1.12f)
                .Key("body", 0.45f, AnimationChannel.ScaleY, 1f)
                .Key("wing-l", 0f, AnimationChannel.Roll, 0f)
                .Key("wing-l", 0.15f, AnimationChannel.Roll, -35f)
                .Key("wing-l", 0.4f, AnimationChannel.Roll, 0f)
                .Key("wing-r", 0f, AnimationChannel.Roll, 0f)
                .Key("wing-r", 0.15f, AnimationChannel.Roll, 35f)
                .Key("wing-r", 0.4f, AnimationChannel.Roll, 0f);
            rig.Clip("fly", 0.26f)
                .Swing("wing-l", AnimationChannel.Roll, 55f, 0f, 1f)
                .Swing("wing-r", AnimationChannel.Roll, -55f, 0f, 1f)
                .Swing("body", AnimationChannel.OffsetY, 0.03f, 0.25f, 1f)
                .Key("head", 0f, AnimationChannel.Pitch, 12f);
            rig.Clip("tuck", 0.5f)
                .Key("wing-l", 0f, AnimationChannel.Roll, 0f)
                .Key("wing-r", 0f, AnimationChannel.Roll, 0f)
                .Key("head", 0f, AnimationChannel.Pitch, 0f);
            Play("tuck", 0f);
            Place(home, outward);
            works.Ctx.Log.Info("cuckoo clock: at " + cell + " floor " + floor.ToString("0.00") + ", house " + home.ToString("F2") + ", swoops row z " + laneZ + " from " + laneStart.ToString("F1") + " to " + laneEnd.ToString("F1") + " (art " + art + ")");
        }

        private static float Ground(Vector3 at, float fallback)
        {
            float best = float.MinValue;
            foreach (RaycastHit h in Physics.RaycastAll(new Vector3(at.x, at.y + 8f, at.z), Vector3.down, 20f, ~0, QueryTriggerInteraction.Ignore))
            {
                string layer = LayerMask.LayerToName(h.collider.gameObject.layer);
                if (layer == "Ground" && h.point.y > best && h.point.y < at.y + 3f)
                {
                    best = h.point.y;
                }
            }
            return best == float.MinValue ? fallback : best;
        }

        private static int LaneRow(out int minX, out int maxX)
        {
            int bestZ = 0;
            int bestCount = -1;
            minX = 0;
            maxX = 0;
            for (int z = -6; z <= 6; z++)
            {
                int count = 0;
                int lo = int.MaxValue;
                int hi = int.MinValue;
                for (int x = -12; x <= 12; x++)
                {
                    if (Kitchen.Walkable(new Cell(x, z)))
                    {
                        count++;
                        lo = Mathf.Min(lo, x);
                        hi = Mathf.Max(hi, x);
                    }
                }
                if (count > bestCount)
                {
                    bestCount = count;
                    bestZ = z;
                    minX = lo;
                    maxX = hi;
                }
            }
            return bestZ;
        }

        private void Play(string name, float fade)
        {
            if (clip != name)
            {
                clip = name;
                rig.Play(name, fade);
            }
        }

        private void Place(Vector3 at, Vector3 forward)
        {
            rig.Root.transform.position = at;
            forward.y = Mathf.Clamp(forward.y, -0.5f, 0.5f);
            if (forward.sqrMagnitude > 0.0001f)
            {
                rig.Root.transform.rotation = Quaternion.LookRotation(-forward.normalized);
            }
        }

        private static Vector3 Bezier(Vector3 a, Vector3 c, Vector3 b, float u)
        {
            float v = 1f - u;
            return v * v * a + 2f * v * u * c + u * u * b;
        }

        internal void Update(float t)
        {
            float limit = Kitchen.TimeLimit;
            minute.localRotation = Quaternion.Euler(0f, 0f, -Hour.MinuteDegrees(t));
            hour.localRotation = Quaternion.Euler(0f, 0f, -Hour.HourDegrees(t));
            gearA.localRotation = Quaternion.Euler(0f, 0f, t * 24f);
            gearB.localRotation = Quaternion.Euler(0f, 0f, -t * 32f + 10f);
            float local;
            int strike;
            CuckooPhase phase = Hour.Cuckoo(t, limit, out local, out strike);
            if (strike != lastStrike && phase != CuckooPhase.Home)
            {
                lastStrike = strike;
                calls = 0;
                works.Ctx.Log.Info("cuckoo: strike " + strike + " (" + ((int)(Hour.StartHour + strike) % 12 == 0 ? 12 : (int)(Hour.StartHour + strike) % 12) + " o'clock) at " + t.ToString("0.00"));
            }
            float door = 0f;
            float laneGlow = 0f;
            float size = 1f;
            Vector3 at = home;
            Vector3 heading = outward;
            switch (phase)
            {
                case CuckooPhase.Home:
                    Play("tuck", 0.2f);
                    break;
                case CuckooPhase.Open:
                    {
                        float u = Ease.InOut(local / Hour.Open);
                        door = u;
                        at = Vector3.Lerp(home, perch, u);
                        size = Mathf.Lerp(1f, PerchSize, u);
                        Play("perch", 0.1f);
                        laneGlow = 0.4f * u;
                        break;
                    }
                case CuckooPhase.Call:
                    {
                        door = 1f;
                        at = perch;
                        size = PerchSize;
                        Play("call", 0.1f);
                        int n = Mathf.Min(2, (int)(local / (Hour.Call / Hour.Calls)));
                        if (n >= calls)
                        {
                            calls = n + 1;
                            works.Sound("UIPop", "UIEmoteHi", "UISelect");
                        }
                        laneGlow = 0.55f + 0.35f * Mathf.Sin(local * 14f);
                        works.Announce("CUCKOO!", new Color(1f, 0.85f, 0.45f), Mathf.Clamp01(local * 4f));
                        break;
                    }
                case CuckooPhase.Dive:
                    {
                        door = 1f;
                        float u = Ease.InOut(local / Hour.Dive);
                        Vector3 c = new Vector3(laneStart.x + 0.6f, perch.y + 0.4f, laneStart.z + 1.2f);
                        at = Bezier(perch, c, laneStart, u);
                        size = Mathf.Lerp(PerchSize, FlightSize, u);
                        heading = Bezier(perch, c, laneStart, Mathf.Min(1f, u + 0.05f)) - at;
                        if (u > 0.95f)
                        {
                            heading = laneEnd - laneStart;
                        }
                        Play("fly", 0.1f);
                        laneGlow = 0.9f;
                        works.Announce("CUCKOO!", new Color(1f, 0.85f, 0.45f), 1f - local / Hour.Dive * 0.5f);
                        break;
                    }
                case CuckooPhase.Swoop:
                    {
                        door = 1f;
                        float u = local / Hour.Swoop;
                        at = Vector3.Lerp(laneStart, laneEnd, u) + Vector3.up * 0.06f * Mathf.Sin(u * Mathf.PI * 6f);
                        size = FlightSize;
                        heading = laneEnd - laneStart;
                        Play("fly", 0.1f);
                        laneGlow = 0.9f * (1f - u);
                        Hit(at, heading);
                        break;
                    }
                case CuckooPhase.Climb:
                    {
                        door = 1f;
                        float u = Ease.InOut(local / Hour.Climb);
                        Vector3 c = new Vector3((laneEnd.x + perch.x) / 2f, perch.y + 2.4f, (laneEnd.z + perch.z) / 2f);
                        at = Bezier(laneEnd, c, perch, u);
                        size = Mathf.Lerp(FlightSize, PerchSize, u);
                        heading = Bezier(laneEnd, c, perch, Mathf.Min(1f, u + 0.05f)) - at;
                        if (u > 0.9f)
                        {
                            heading = Vector3.Lerp(heading.normalized, outward, (u - 0.9f) * 10f);
                        }
                        Play("fly", 0.1f);
                        break;
                    }
                case CuckooPhase.Close:
                    {
                        float u = Ease.InOut(local / Hour.Close);
                        door = 1f - u;
                        at = Vector3.Lerp(perch, home, u);
                        size = Mathf.Lerp(PerchSize, 1f, u);
                        Play("tuck", 0.15f);
                        break;
                    }
            }
            if (phase != lastPhase)
            {
                lastPhase = phase;
                if (phase == CuckooPhase.Swoop)
                {
                    works.Ctx.Log.Info("cuckoo: swooping row z " + laneZ + " at " + t.ToString("0.00"));
                }
            }
            Place(at, heading);
            rig.Root.transform.localScale = Vector3.one * size;
            doorL.localRotation = Quaternion.Euler(0f, 110f * door, 0f);
            doorR.localRotation = Quaternion.Euler(0f, 180f - 110f * door, 0f);
            lane.gameObject.SetActive(laneGlow > 0.01f);
            for (int i = 0; i < chevrons.Count; i++)
            {
                float wave = 0.75f + 0.25f * Mathf.Sin(t * 10f + i * 0.9f);
                chevrons[i].localScale = Vector3.one * Mathf.Clamp01(laneGlow * 1.4f) * wave;
            }
        }

        private void Hit(Vector3 at, Vector3 heading)
        {
            Vector3 dir = heading;
            dir.y = 0f;
            dir.Normalize();
            foreach (GameObject chef in ContentApi.Chefs)
            {
                if (chef == null || !chef.activeInHierarchy)
                {
                    continue;
                }
                Vector3 d = chef.transform.position - at;
                d.y = 0f;
                if (d.magnitude < Reach)
                {
                    Vector3 away = Vector3.Project(d, Vector3.Cross(Vector3.up, dir));
                    if (away.sqrMagnitude < 0.0001f)
                    {
                        away = Vector3.back;
                    }
                    works.Knock(chef, dir * 6.5f + away.normalized * 2.5f, "cuckoo");
                }
            }
        }
    }
}
