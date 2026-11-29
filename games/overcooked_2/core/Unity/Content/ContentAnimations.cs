using System;
using System.Collections.Generic;
using Swofty.Overcooked2.Content;
using UnityEngine;

namespace Swofty.Overcooked2.Core
{
    internal static class ContentAnimations
    {
        internal static event Action<int, string> Played;

        internal static void Play(Component chef, string id)
        {
            ContentItem item = Content.Content.Find(id);
            AnimationDefinition def = item == null ? null : item.Definition as AnimationDefinition;
            if (def == null)
            {
                ContentRuntime.Log.Warn("content: no animation " + id);
                return;
            }
            Transform model = ModelOf(chef);
            if (model == null)
            {
                return;
            }
            ChefAnimator a = model.GetComponent<ChefAnimator>() ?? model.gameObject.AddComponent<ChefAnimator>();
            a.Begin(def);
            Action<int, string> handler = Played;
            if (handler != null)
            {
                handler(ContentMovement.Chefs().IndexOf(chef), id);
            }
        }

        internal static Transform ModelOf(Component chef)
        {
            Animator best = null;
            foreach (Animator a in chef.GetComponentsInChildren<Animator>(true))
            {
                if (a.transform != chef.transform && (best == null || Depth(a.transform) < Depth(best.transform)))
                {
                    best = a;
                }
            }
            return best != null ? best.transform : (chef.transform.childCount > 0 ? chef.transform.GetChild(0) : null);
        }

        private static int Depth(Transform t)
        {
            int d = 0;
            for (Transform p = t; p != null; p = p.parent)
            {
                d++;
            }
            return d;
        }

        internal static List<AnimationDefinition> WithTrigger(AnimationTrigger trigger, string recipe)
        {
            List<AnimationDefinition> list = new List<AnimationDefinition>();
            foreach (ContentItem item in Content.Content.All)
            {
                AnimationDefinition def = item.Definition as AnimationDefinition;
                if (def == null || (def.Triggers & trigger) == 0)
                {
                    continue;
                }
                if (trigger == AnimationTrigger.Serve && def.RecipeList.Count > 0 && (recipe == null || !def.RecipeList.Contains(recipe)))
                {
                    continue;
                }
                list.Add(def);
            }
            return list;
        }

        internal static string IdOf(AnimationDefinition def)
        {
            foreach (ContentItem item in Content.Content.All)
            {
                if (ReferenceEquals(item.Definition, def))
                {
                    return item.Id;
                }
            }
            return null;
        }
    }

    internal sealed class ChefAnimator : MonoBehaviour
    {
        private AnimationDefinition def;
        private float start;
        private Vector3 basePos;
        private Quaternion baseRot;
        private Vector3 baseScale;
        private bool running;

        internal void Begin(AnimationDefinition d)
        {
            if (running)
            {
                Restore();
            }
            def = d;
            start = Time.time;
            basePos = transform.localPosition;
            baseRot = transform.localRotation;
            baseScale = transform.localScale;
            running = true;
        }

        private void LateUpdate()
        {
            if (!running)
            {
                return;
            }
            float t = Time.time - start;
            if (t >= def.Duration)
            {
                Restore();
                return;
            }
            transform.localPosition = basePos + new Vector3(def.Sample(AnimationChannel.OffsetX, t), def.Sample(AnimationChannel.OffsetY, t), def.Sample(AnimationChannel.OffsetZ, t));
            transform.localRotation = baseRot * Quaternion.Euler(def.Sample(AnimationChannel.Pitch, t), def.Sample(AnimationChannel.Yaw, t), def.Sample(AnimationChannel.Roll, t));
            float s = def.Sample(AnimationChannel.Scale, t);
            float sy = def.Sample(AnimationChannel.ScaleY, t);
            transform.localScale = new Vector3(baseScale.x * s, baseScale.y * s * sy, baseScale.z * s);
        }

        private void Restore()
        {
            transform.localPosition = basePos;
            transform.localRotation = baseRot;
            transform.localScale = baseScale;
            running = false;
        }

        private void OnDisable()
        {
            if (running)
            {
                Restore();
            }
        }
    }
}
