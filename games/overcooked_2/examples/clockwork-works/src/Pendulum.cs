using Swofty.Overcooked2.Content;
using UnityEngine;
using ContentApi = Swofty.Overcooked2.Content.Content;

namespace ClockworkWorks
{
    internal sealed class Pendulum
    {
        private const float PivotHeight = 3.3f;
        private const float Rod = 2.7f;
        private const float BobRadius = 0.36f;
        private const float Reach = 0.38f;

        private readonly Works works;
        private readonly Vector3 pivot;
        private readonly Vector3 across;
        private readonly Transform arm;
        private readonly Transform bob;
        private float lastSign;

        internal Pendulum(Works works, GameObject go, Cell cell)
        {
            this.works = works;
            Vector3 f = go.transform.forward;
            across = Mathf.Abs(f.x) >= Mathf.Abs(f.z) ? new Vector3(0f, 0f, 1f) : new Vector3(1f, 0f, 0f);
            float floor = go.transform.position.y;
            Vector3 centre = Kitchen.PosOf(cell, floor);
            pivot = centre + Vector3.up * PivotHeight;
            Quaternion facing = Quaternion.LookRotation(Vector3.Cross(across, Vector3.up));
            Transform mount = works.Part("Pendulum mount", "pendulum-mount", works.Opaque, works.transform, pivot, Vector3.zero);
            mount.rotation = facing;
            arm = new GameObject("Pendulum arm").transform;
            arm.SetParent(works.transform, false);
            arm.position = pivot;
            Transform rod = works.Part("Pendulum rod", "pendulum-rod", works.Opaque, arm);
            rod.localScale = new Vector3(1.6f, Rod - BobRadius, 1.6f);
            bob = works.Part("Pendulum bob", "pendulum-bob", works.Opaque, arm);
            bob.localPosition = new Vector3(0f, -Rod, 0f);
            works.Ctx.Log.Info("pendulum: over " + cell + " swinging along " + across + ", bob lowest at " + (pivot.y - Rod - BobRadius).ToString("0.00"));
        }

        internal void Update(float t)
        {
            float a = Hour.PendulumAngle(t);
            Vector3 axis = Vector3.Cross(across, Vector3.up);
            arm.rotation = Quaternion.AngleAxis(a, axis) * Quaternion.LookRotation(Vector3.Cross(across, Vector3.up));
            Vector3 at = bob.position;
            float speed = Hour.PendulumSpeed(t);
            float sign = Mathf.Sign(speed);
            if (sign != lastSign && lastSign != 0f)
            {
                works.Sound("UI_Roulette_Click", "UISelect");
            }
            lastSign = sign;
            Vector3 dir = Quaternion.AngleAxis(a, axis) * across;
            dir.y = 0f;
            dir = dir.normalized * sign;
            foreach (GameObject chef in ContentApi.Chefs)
            {
                if (chef == null || !chef.activeInHierarchy)
                {
                    continue;
                }
                Vector3 d = chef.transform.position - at;
                float up = d.y;
                d.y = 0f;
                if (d.magnitude < BobRadius + Reach && up > -1.6f && up < 0.5f && Mathf.Abs(speed) > 0.25f)
                {
                    Vector3 side = Vector3.Project(d, Vector3.Cross(Vector3.up, across)).normalized * 0.4f;
                    works.Knock(chef, (dir * 7.5f) + side, "pendulum");
                }
            }
        }
    }
}
