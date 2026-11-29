using System;
using System.Collections;
using System.Collections.Generic;
using System.Reflection;
using HarmonyLib;
using Swofty.Overcooked2.Content;
using UnityEngine;

namespace Swofty.Overcooked2.Core
{
    internal static class InstructionsPopup
    {
        internal const float GuestWaitSeconds = 35f;

        private static readonly Vector2 PictureCentre = new Vector2(0f, 40f);
        private static readonly Vector2 TextOnlySize = new Vector2(1100f, 470f);
        private static readonly Vector2 PageNumberPosition = new Vector2(560f, -318f);

        private static CoreHost host;
        private static int dismissals;
        private static Sprite blank;

        internal static void Install(Harmony harmony, CoreHost coreHost)
        {
            host = coreHost;
            Type intro = R.T("LevelIntroFlowroutine");
            MethodInfo run = intro == null ? null : AccessTools.Method(intro, "Run");
            if (run == null)
            {
                host.Log.Warn("level instructions: the game has no LevelIntroFlowroutine.Run; levels show no instructions");
                return;
            }
            harmony.Patch(run, postfix: new HarmonyMethod(typeof(InstructionsPopup), nameof(RunPostfix)));
            Type client = R.T("ClientTutorialPopupController");
            MethodInfo apply = client == null ? null : AccessTools.Method(client, "ApplyServerEvent");
            if (apply != null)
            {
                harmony.Patch(apply, postfix: new HarmonyMethod(typeof(InstructionsPopup), nameof(DismissedPostfix)));
            }
            else
            {
                host.Log.Warn("level instructions: the game has no tutorial dismiss message; guests turn pages on a timer");
            }
        }

        internal static void OnSceneLoaded()
        {
            dismissals = 0;
        }

        private static void DismissedPostfix()
        {
            dismissals++;
        }

        private static void RunPostfix(MonoBehaviour __instance, ref IEnumerator __result)
        {
            LevelFile level = CustomLevels.Current;
            if (level == null || level.Instructions == null || __instance == null)
            {
                return;
            }
            try
            {
                string problem;
                List<ShownPage> pages = InstructionsPages.For(level, Content.Content.Find, out problem);
                if (pages == null)
                {
                    host.Log.Warn("custom level " + level.Id + ": no instructions shown: " + problem);
                    return;
                }
                __result = new Routine(new Show(__instance, pages, level.Id), __result);
            }
            catch (Exception e)
            {
                host.Log.Error("custom level " + level.Id + ": instructions: " + Events.Describe(e));
            }
        }

        private sealed class Routine : IEnumerator
        {
            private Show show;
            private IEnumerator steps;
            private readonly IEnumerator original;

            internal Routine(Show show, IEnumerator original)
            {
                this.show = show;
                this.original = original;
            }

            public object Current { get; private set; }

            public bool MoveNext()
            {
                if (show != null)
                {
                    try
                    {
                        if (steps == null)
                        {
                            steps = show.Steps();
                        }
                        if (steps.MoveNext())
                        {
                            Current = steps.Current;
                            return true;
                        }
                    }
                    catch (Exception e)
                    {
                        host.Log.Error("level instructions failed; the round starts: " + Events.Describe(e));
                        show.Close();
                    }
                    show = null;
                }
                if (original != null && original.MoveNext())
                {
                    Current = original.Current;
                    return true;
                }
                return false;
            }

            public void Reset()
            {
                throw new NotSupportedException();
            }
        }

        private sealed class Show
        {
            private readonly MonoBehaviour flow;
            private readonly List<ShownPage> pages;
            private readonly string levelId;
            private readonly object pauseKey = new object();
            private object time;
            private Behaviour hud;
            private Behaviour hover;
            private GameObject ui;
            private bool open;

            internal Show(MonoBehaviour flow, List<ShownPage> pages, string levelId)
            {
                this.flow = flow;
                this.pages = pages;
                this.levelId = levelId;
            }

            internal IEnumerator Steps()
            {
                GameObject prefab = Prefab();
                if (prefab == null)
                {
                    host.Log.Warn("custom level " + levelId + ": the kitchen has no tutorial popup to show instructions in");
                    yield break;
                }
                Component controller = flow.GetComponent(R.T("TutorialPopupController"));
                bool online = Online();
                bool leader = !online || IsHost();
                host.Log.Info("custom level " + levelId + ": showing " + pages.Count + " page(s) of instructions" + (online ? leader ? " as the host" : " as a guest" : string.Empty)
                    + (controller == null ? " (the kitchen has no popup controller; guests use a timer)" : string.Empty));
                Open();
                for (int i = 0; i < pages.Count; i++)
                {
                    if (!leader && dismissals > i)
                    {
                        continue;
                    }
                    ui = Spawn(prefab, pages[i]);
                    ui.SetActive(true);
                    Audio("TutorialPopIn");
                    if (leader)
                    {
                        IEnumerator dismiss = (IEnumerator)R.Call(flow, "TutorialDismissRoutine", ui);
                        while (dismiss.MoveNext())
                        {
                            yield return null;
                        }
                        if (online && controller != null)
                        {
                            TellGuests(controller, i);
                        }
                    }
                    else
                    {
                        float until = Time.realtimeSinceStartup + GuestWaitSeconds;
                        while (dismissals <= i && Time.realtimeSinceStartup < until)
                        {
                            yield return null;
                        }
                        if (dismissals <= i)
                        {
                            host.Log.Warn("custom level " + levelId + ": the host didn't turn page " + (i + 1) + " in " + GuestWaitSeconds + " s; turning it here");
                        }
                    }
                    UnityEngine.Object.Destroy(ui);
                    ui = null;
                }
                Close();
            }

            private void TellGuests(Component controller, int page)
            {
                try
                {
                    R.Call(controller, "OnTutorialDismissed");
                }
                catch (Exception e)
                {
                    host.Log.Warn("custom level " + levelId + ": guests weren't told page " + (page + 1) + " was turned; they turn it on a timer: " + Events.Describe(e));
                }
            }

            private GameObject Prefab()
            {
                object data = R.Get(flow, "m_data");
                object popup = data == null ? null : R.Get(data, "TutorialPopup");
                return popup == null ? null : R.Get(popup, "Prefab") as GameObject;
            }

            private void Open()
            {
                open = true;
                time = Manager("TimeManager");
                Pause(true);
                hud = NamedCanvas("ScalingHUDCanvas");
                hover = NamedCanvas("HoverIconCanvas");
                if (hud != null)
                {
                    hud.enabled = false;
                }
                if (hover != null)
                {
                    hover.enabled = false;
                }
            }

            internal void Close()
            {
                if (!open)
                {
                    return;
                }
                open = false;
                if (ui != null)
                {
                    UnityEngine.Object.Destroy(ui);
                    ui = null;
                }
                Audio("TutorialPopOut");
                if (hud != null)
                {
                    hud.enabled = true;
                }
                if (hover != null)
                {
                    hover.enabled = true;
                }
                Pause(false);
            }

            private void Pause(bool paused)
            {
                if (time == null)
                {
                    return;
                }
                Type layer = R.Need("TimeManager+PauseLayer");
                R.Call(time, "SetPaused", Enum.Parse(layer, "Camera"), paused, pauseKey);
                R.Call(time, "SetPaused", Enum.Parse(layer, "Main"), paused, pauseKey);
            }

            private void Audio(string tag)
            {
                try
                {
                    R.SCall(R.Need("GameUtils"), "TriggerAudio", R.Enum("GameOneShotAudioTag", tag), flow.gameObject.layer);
                }
                catch (Exception e)
                {
                    host.Log.Warn("level instructions: no " + tag + " sound: " + Events.Describe(e));
                }
            }

            private GameObject Spawn(GameObject prefab, ShownPage page)
            {
                object popup = Activator.CreateInstance(R.Need("TutorialPopup"));
                R.Set(popup, "Prefab", prefab);
                R.Set(popup, "Title", "Text.Tutorial.NewRecipe");
                R.Set(popup, "Description", "Text.Tutorial.NewRecipe");
                R.Set(popup, "LabelText", "Text.Tutorial.NewRecipe");
                Sprite picture = page.Image == null ? null : ContentAssets.Sprite(page.Image);
                R.Set(popup, "SplashImage", picture ?? Blank());
                GameObject go = (GameObject)R.Call(popup, "Spawn");
                go.SetActive(false);
                go.name = "Swofty Instructions";
                SetText(Child(go, "Title"), page.Title);
                if (page.Label != null)
                {
                    SetText(Child(go, "Label"), page.Label);
                }
                Transform text = Child(go, "Description");
                SetText(text, page.Text);
                Transform steps = Child(go, "StepsImage");
                if (picture != null)
                {
                    R.Set(steps.GetComponent(R.Need("UnityEngine.UI.Image")), "preserveAspect", true);
                    FitText(text, 16, null);
                }
                else
                {
                    steps.gameObject.SetActive(false);
                    RectTransform r = (RectTransform)text;
                    r.anchoredPosition = PictureCentre;
                    r.sizeDelta = TextOnlySize;
                    FitText(text, 20, 44);
                }
                if (page.Count > 1)
                {
                    PageNumber(text, page);
                }
                return go;
            }

            private static void PageNumber(Transform text, ShownPage page)
            {
                GameObject number = UnityEngine.Object.Instantiate(text.gameObject, text.parent, false);
                number.name = "PageNumber";
                RectTransform r = (RectTransform)number.transform;
                r.anchoredPosition = PageNumberPosition;
                r.sizeDelta = new Vector2(160f, 50f);
                Component t = number.GetComponent(R.Need("UnityEngine.UI.Text"));
                R.Set(t, "resizeTextForBestFit", false);
                R.Set(t, "fontSize", 30);
                R.Set(t, "alignment", TextAnchor.MiddleRight);
                SetText(number.transform, page.Number + "/" + page.Count);
            }

            private static void FitText(Transform text, int min, object max)
            {
                Component t = text.GetComponent(R.Need("UnityEngine.UI.Text"));
                int size = max == null ? (int)R.Get(t, "fontSize") : (int)max;
                R.Set(t, "fontSize", size);
                R.Set(t, "resizeTextMinSize", min);
                R.Set(t, "resizeTextMaxSize", size);
                R.Set(t, "resizeTextForBestFit", true);
            }

            private static void SetText(Transform t, string text)
            {
                if (t == null)
                {
                    return;
                }
                Component c = t.GetComponent(R.Need("T17Text"));
                if (c != null)
                {
                    R.Call(c, "SetNonLocalizedText", text ?? string.Empty);
                }
            }

            private static Transform Child(GameObject go, string name)
            {
                Transform t = go.transform.Find(name);
                if (t == null)
                {
                    throw new MissingMemberException("the tutorial popup has no " + name);
                }
                return t;
            }

            private static Sprite Blank()
            {
                if (blank == null)
                {
                    Texture2D tex = new Texture2D(4, 4, TextureFormat.RGBA32, false);
                    Color32[] clear = new Color32[16];
                    tex.SetPixels32(clear);
                    tex.Apply();
                    tex.hideFlags = HideFlags.DontUnloadUnusedAsset;
                    blank = Sprite.Create(tex, new Rect(0f, 0f, 4f, 4f), new Vector2(0.5f, 0.5f));
                    blank.hideFlags = HideFlags.DontUnloadUnusedAsset;
                }
                return blank;
            }

            private static object Manager(string name)
            {
                MethodInfo require = AccessTools.Method(R.Need("GameUtils"), "RequestManager");
                return require.MakeGenericMethod(R.Need(name)).Invoke(null, null);
            }

            private static Behaviour NamedCanvas(string name)
            {
                GameObject go = R.SCall(R.Need("GameUtils"), "GetNamedCanvas", name) as GameObject;
                return go == null ? null : go.GetComponent<Canvas>();
            }

            private static bool Online()
            {
                Type status = R.T("ConnectionStatus");
                return status != null && (bool)R.SCall(status, "IsInSession");
            }

            private static bool IsHost()
            {
                Type status = R.T("ConnectionStatus");
                return status == null || (bool)R.SCall(status, "IsHost");
            }
        }
    }
}
