using System;
using System.Collections;
using System.Collections.Generic;
using System.Reflection;
using HarmonyLib;
using UnityEngine;
using UnityEngine.SceneManagement;

namespace Swofty.Overcooked2.Core
{
    internal sealed class LevelBackend : ILevelBackend
    {
        public void Play(LevelFile level)
        {
            CoreBehaviour.Post(() => LevelRunner.Start(level, false));
        }

        public void OpenEditor(LevelFile level)
        {
            CoreBehaviour.Post(() => LevelEditor.Open(level));
        }
    }

    internal static class LevelRunner
    {
        internal const string MainMenuScene = "StartScreen";

        private static CoreHost host;
        private static LevelInbox inbox;
        private static float nextPoll;
        private static bool playLevelDone;
        private static LevelFile editing;
        private static LevelFile pendingAtMenu;
        private static bool pendingEdit;
        private static readonly System.Random random = new System.Random();

        internal static LevelFile Editing
        {
            get { return editing; }
        }

        internal static LevelFile TestReturn;

        internal static bool TestDirty;

        internal static LevelInbox Inbox
        {
            get { return inbox; }
        }

        internal static string LevelsDir
        {
            get { return host == null || host.Session == null ? null : host.Session.EffectiveLevelsDir; }
        }

        internal static System.Random Random
        {
            get { return random; }
        }

        internal static void Install(Harmony harmony, CoreHost coreHost)
        {
            host = coreHost;
            CustomLevels.Backend = new LevelBackend();
            HookSet hooks = new HookSet((name, e) => host.Log.Error("custom levels: the " + name + " hook failed: " + Events.Describe(e)));
            if (host.Session != null)
            {
                hooks.Install("session inbox", () => inbox = new LevelInbox(host.Session.Inbox, host.Session.Outbox));
            }
            Type messenger = R.T("ServerMessenger");
            Type state = R.T("GameState");
            if (messenger == null || state == null)
            {
                host.Log.Error("the game has no ServerMessenger; custom levels are off");
                return;
            }
            hooks.Install("ServerMessenger.LoadLevel", () => Patch(harmony, AccessTools.Method(messenger, "LoadLevel", new[] { typeof(string), state, typeof(bool), state }), "LoadLevelPrefix", null));
            hooks.Install("NetworkUtils.LevelLoadByName", () => Patch(harmony, AccessTools.Method(R.T("NetworkUtils"), "LevelLoadByName"), "LoadByNamePrefix", "LoadByNamePostfix"));
            hooks.Install("ServerFlowControllerBase.StartFlow", () => Patch(harmony, AccessTools.Method(R.T("ServerFlowControllerBase"), "StartFlow"), "StartFlowPrefix", null));
            hooks.Install("GameProgress.RecordLevelScore", () => Patch(harmony, AccessTools.Method(R.T("GameProgress"), "RecordLevelScore"), "SkipInCustomLevel", null));
            hooks.Install("GameProgress.RecordLevelProgress", () => Patch(harmony, AccessTools.Method(R.T("GameProgress"), "RecordLevelProgress"), "SkipProgressInCustomLevel", null));
            hooks.Install("GameProgress.SetLastLevelEntered", () => Patch(harmony, AccessTools.Method(R.T("GameProgress"), "SetLastLevelEntered"), "SkipInCustomLevel", null));
            hooks.Install("GameUtils.GetLevelID", () => Patch(harmony, AccessTools.Method(R.T("GameUtils"), "GetLevelID"), null, "LevelIdPostfix"));
            hooks.Install("CoopStarRatingUIController.SetScoreData", () => Patch(harmony, AccessTools.DeclaredMethod(R.T("CoopStarRatingUIController"), "SetScoreData", new[] { typeof(object) }), null, "ResultsTitlePostfix"));
            hooks.Install("LogicalButtonBase.CanProcessInput", () => Patch(harmony, AccessTools.Method(R.T("LogicalButtonBase"), "CanProcessInput"), null, "BlockInputPostfix"));
            hooks.Install("LogicalPadValue.CanProcessInput", () => PatchPadValues(harmony));
            hooks.Install("LogicalKeycodeValue.GetValue", () => Patch(harmony, AccessTools.Method(R.T("LogicalKeycodeValue"), "GetValue"), "BlockValuePrefix", null));
            hooks.Install("ClientCutsceneController.StartCutscene", () => Patch(harmony, AccessTools.Method(R.T("ClientCutsceneController"), "StartCutscene"), null, "SkipCutscenePostfix"));
            hooks.Install("level instructions", () => InstructionsPopup.Install(harmony, host));
            hooks.Install("Level Editor menu button", () => MainMenu.AddButton("swofty.levels", "Level Editor", () => LevelEditor.OpenPicker()));
        }

        private static void PatchPadValues(Harmony harmony)
        {
            Type pad = R.T("LogicalPadValue`1");
            Type provider = R.T("PCPadInputProvider");
            if (pad == null || provider == null)
            {
                host.Log.Warn("custom levels: no pad input to block in the editor");
                return;
            }
            Patch(harmony, AccessTools.Method(pad.MakeGenericType(provider), "CanProcessInput"), null, "BlockInputPostfix");
        }

        private static void Patch(Harmony harmony, MethodInfo target, string prefix, string postfix)
        {
            if (target == null)
            {
                host.Log.Warn("custom levels: a game method to patch is missing (" + (prefix ?? postfix) + ")");
                return;
            }
            HarmonyMethod pre = null;
            if (prefix != null)
            {
                pre = new HarmonyMethod(typeof(LevelRunner), prefix);
                pre.priority = Priority.Last;
            }
            try
            {
                harmony.Patch(target, prefix: pre, postfix: postfix == null ? null : new HarmonyMethod(typeof(LevelRunner), postfix));
            }
            catch (Exception e)
            {
                host.Log.Error("custom levels: cannot patch " + target.DeclaringType.Name + "." + target.Name + ": " + Events.Describe(e));
            }
        }

        internal static void OnMainMenuShown()
        {
            BaseKitchens.Refresh();
            if (pendingAtMenu != null)
            {
                LevelFile level = pendingAtMenu;
                bool edit = pendingEdit;
                pendingAtMenu = null;
                Start(level, edit);
                return;
            }
            if (!playLevelDone && host.Session != null && !string.IsNullOrEmpty(host.Session.PlayLevel))
            {
                playLevelDone = true;
                PlayDir(host.Session.PlayLevel, "session play_level");
            }
        }

        internal static void Tick()
        {
            if (inbox == null || !host.MainMenuSeen || Time.realtimeSinceStartup < nextPoll)
            {
                return;
            }
            nextPoll = Time.realtimeSinceStartup + 1f;
            try
            {
                List<string> errors = new List<string>();
                List<LevelCommand> commands = inbox.Take(errors);
                foreach (string e in errors)
                {
                    host.Log.Warn("inbox " + e);
                }
                foreach (LevelCommand c in commands)
                {
                    Handle(c);
                }
            }
            catch (Exception e)
            {
                host.Log.Error("inbox: " + Events.Describe(e));
            }
        }

        private static void Handle(LevelCommand c)
        {
            switch (c.Cmd)
            {
                case "play_level":
                    GameDialogs.CloseShown();
                    PlayDir(c.Dir, "inbox " + c.File);
                    break;
                case "open_editor":
                    GameDialogs.CloseShown();
                    if (string.IsNullOrEmpty(c.Dir))
                    {
                        host.Log.Info("inbox " + c.File + ": open_editor (new level)");
                        LevelEditor.OpenPicker();
                        break;
                    }
                    try
                    {
                        LevelFile level = LevelStore.Load(c.Dir);
                        host.Log.Info("inbox " + c.File + ": open_editor " + level.Id + " \"" + level.Name + "\"");
                        LevelEditor.Open(level);
                    }
                    catch (FormatException e)
                    {
                        host.Log.Warn("inbox " + c.File + ": open_editor refused: " + e.Message);
                        Dialogs.Message("Level Editor", "This level can't be opened.\n" + e.Message);
                    }
                    break;
                case "load_addons":
                    ContentInbox.LoadAddons(c, Send);
                    break;
                default:
                    host.Log.Warn("inbox " + c.File + ": unknown cmd " + c.Cmd);
                    break;
            }
        }

        private static void PlayDir(string dir, string from)
        {
            LevelFile level;
            try
            {
                level = LevelStore.Load(dir);
            }
            catch (Exception e)
            {
                host.Log.Warn(from + ": play_level refused: " + e.Message);
                Send(LevelInbox.LevelRefused(IdFromDir(dir), e.Message));
                Dialogs.Message("Custom Level", "This level can't be played.\n" + e.Message);
                return;
            }
            host.Log.Info(from + ": play_level " + level.Id + " \"" + level.Name + "\" v" + level.Version);
            Start(level, false);
        }

        private static string IdFromDir(string dir)
        {
            try
            {
                return string.IsNullOrEmpty(dir) ? string.Empty : System.IO.Path.GetFileName(dir.TrimEnd('/', '\\'));
            }
            catch (ArgumentException)
            {
                return string.Empty;
            }
        }

        internal static void Send(string json)
        {
            if (inbox == null)
            {
                return;
            }
            try
            {
                inbox.Send(json);
            }
            catch (Exception e)
            {
                host.Log.Warn("cannot write to the outbox: " + e.Message);
            }
        }

        internal static void Refuse(LevelFile level, string reason)
        {
            host.Log.Warn("custom level " + level.Id + " refused: " + reason);
            Send(LevelInbox.LevelRefused(level.Id, reason));
            Dialogs.Message("Custom Level", reason);
        }

        internal static string Check(LevelFile level)
        {
            if (!BaseKitchens.Ready)
            {
                BaseKitchens.Refresh();
            }
            BaseKitchen kitchen = BaseKitchens.Find(level.Base.Scene);
            if (kitchen == null)
            {
                return "\"" + level.Name + "\" is built on the kitchen " + level.Base.Title + " (" + level.Base.Scene + "), which this copy of the game doesn't have.";
            }
            if (!DlcAvailable(kitchen.Dlc))
            {
                return "\"" + level.Name + "\" is built on " + level.Base.Title + ", which needs a DLC you don't own.";
            }
            return null;
        }

        private static bool DlcAvailable(int dlc)
        {
            if (dlc < 0)
            {
                return true;
            }
            try
            {
                Type type = R.T("DLCManager");
                UnityEngine.Object manager = type == null ? null : UnityEngine.Object.FindObjectOfType(type);
                if (manager == null)
                {
                    return true;
                }
                foreach (object data in R.List(R.Get(manager, "AllDlc")))
                {
                    if ((int)R.Get(data, "m_DLCID") == dlc)
                    {
                        return (bool)R.Call(manager, "IsDLCAvailable", data);
                    }
                }
            }
            catch (Exception e)
            {
                host.Log.Warn("custom levels: could not check DLC " + dlc + ": " + e.Message);
            }
            return true;
        }

        internal static bool AddonsReady(LevelFile level, bool edit)
        {
            List<MissingAddon> missing = LevelAddons.Missing(level, Runtime.Addons);
            if (missing.Count == 0)
            {
                return true;
            }
            string reason = LevelAddons.Reason(level, missing);
            host.Log.Warn("custom level " + level.Id + (edit ? " not opened: " : " refused: ") + reason);
            if (!edit)
            {
                Send(LevelInbox.LevelRefused(level.Id, reason));
            }
            Send(LevelAddons.NeedAddons("level", level.Id, missing));
            Dialogs.Message(edit ? "Level Editor" : "Custom Level", reason);
            return false;
        }

        private static void EndCurrent()
        {
            LevelFile current = CustomLevels.Current;
            if (current != null)
            {
                CustomLevels.SetCurrent(null);
                host.Log.Info("custom level " + current.Id + " ended");
            }
        }

        internal static void Start(LevelFile level, bool edit)
        {
            if (!AddonsReady(level, edit))
            {
                return;
            }
            string reason = Check(level);
            if (reason != null)
            {
                Refuse(level, reason);
                return;
            }
            if (!CanLaunchHere(level))
            {
                host.Log.Info("custom level " + level.Id + ": going to the main menu first");
                pendingAtMenu = level;
                pendingEdit = edit;
                ToMainMenu();
                return;
            }
            Type status = R.T("ConnectionStatus");
            bool inSession = status != null && (bool)R.SCall(status, "IsInSession");
            bool isHost = status == null || (bool)R.SCall(status, "IsHost");
            if (inSession && RemoteUsers() > 0)
            {
                if (edit)
                {
                    Refuse(level, "Leave the online session to edit levels.");
                    return;
                }
                if (!isHost)
                {
                    Refuse(level, "Only the host can start a custom level.");
                    return;
                }
            }
            MethodInfo before = edit ? null : BeforePlay();
            if (before != null)
            {
                Action start = () => CoreBehaviour.Post(() => Launch(level, false));
                before.Invoke(null, new object[] { level, start });
                return;
            }
            Launch(level, edit);
        }

        private static MethodInfo BeforePlay()
        {
            Type online = typeof(LevelRunner).Assembly.GetType("Swofty.Overcooked2.Core.OnlineLevels");
            return online == null ? null : AccessTools.Method(online, "BeforePlay", new[] { typeof(LevelFile), typeof(Action) });
        }

        internal static int RemoteUsers()
        {
            int remote = 0;
            foreach (object user in Users())
            {
                if (!(bool)R.Get(user, "IsLocal"))
                {
                    remote++;
                }
            }
            return remote;
        }

        internal static List<object> Users()
        {
            List<object> users = new List<object>();
            Type sys = R.T("ServerUserSystem");
            object list = sys == null ? null : R.SGet(sys, "m_Users");
            if (list == null)
            {
                return users;
            }
            int count = (int)R.Get(list, "Count");
            Array items = (Array)R.Get(list, "_items");
            for (int i = 0; i < count; i++)
            {
                users.Add(items.GetValue(i));
            }
            return users;
        }

        private static bool CanLaunchHere(LevelFile level)
        {
            if (AtMainMenu())
            {
                return true;
            }
            BaseKitchen kitchen = BaseKitchens.Find(level.Base.Scene);
            object session = R.SCall(R.Need("GameUtils"), "GetGameSession");
            return kitchen != null && session != null && (int)R.Get(session, "DLC") == kitchen.Dlc;
        }

        private static bool AtMainMenu()
        {
            Type flowType = R.T("T17FrontendFlow");
            UnityEngine.Object flow = flowType == null ? null : R.SGet(flowType, "Instance") as UnityEngine.Object;
            return flow != null && SceneManager.GetActiveScene().name.StartsWith(MainMenuScene, StringComparison.Ordinal);
        }

        internal static void ToMainMenu()
        {
            EndCurrent();
            editing = null;
            TestReturn = null;
            TestDirty = false;
            CustomLevels.Disarm();
            Type setup = R.T("ServerGameSetup");
            R.SSet(setup, "Mode", R.Enum("GameMode", "OnlineKitchen"));
            CallLoadLevel(MainMenuScene, "MainMenu", true, "NotSet");
        }

        private static void Launch(LevelFile level, bool edit)
        {
            BaseKitchen kitchen = BaseKitchens.Find(level.Base.Scene);
            if (kitchen == null)
            {
                Refuse(level, "The base kitchen " + level.Base.Scene + " is missing.");
                return;
            }
            EndCurrent();
            editing = edit ? level : null;
            if (edit)
            {
                CustomLevels.Disarm();
            }
            else
            {
                CustomLevels.Arm(level);
            }
            object session;
            if (AtMainMenu())
            {
                object flow = R.SGet(R.Need("T17FrontendFlow"), "Instance");
                session = R.Call(flow, "StartEmptySession", R.Enum("GameSession+GameType", "Cooperative"), kitchen.Dlc);
            }
            else
            {
                session = R.SCall(R.Need("GameUtils"), "GetGameSession");
            }
            if (session == null)
            {
                Refuse(level, "The game could not start a session for " + level.Base.Title + ".");
                return;
            }
            R.Set(R.Get(session, "TypeSettings"), "WorldMapScene", MainMenuScene);
            R.SSet(R.Need("ServerGameSetup"), "Mode", R.Enum("GameMode", "Party"));
            R.SCall(R.Need("Team17.Online.UserSystemUtils"), "BuildGameInputConfig");
            Type clientTime = R.T("ClientTime");
            if (clientTime != null)
            {
                R.SCall(clientTime, "Update");
                R.SCall(R.Need("ServerMessenger"), "TimeSync", R.SCall(clientTime, "Time"));
            }
            host.Log.Info((edit ? "editing" : "starting") + " custom level " + level.Id + " \"" + level.Name + "\" on " + level.Base.Scene + " (dlc " + kitchen.Dlc + ")");
            CallLoadLevel(level.Base.Scene, "LoadKitchen", true, "RunKitchen");
        }

        internal static void CallLoadLevel(string scene, string start, bool loadingScreen, string hideAt)
        {
            Type messenger = R.Need("ServerMessenger");
            Type state = R.Need("GameState");
            MethodInfo load = AccessTools.Method(messenger, "LoadLevel", new[] { typeof(string), state, typeof(bool), state });
            load.Invoke(null, new object[] { scene, Enum.Parse(state, start), loadingScreen, Enum.Parse(state, hideAt) });
        }

        private static bool IsCustomScene(string scene)
        {
            LevelFile armed = CustomLevels.Pending;
            if (armed != null && armed.Base.Scene == scene)
            {
                return true;
            }
            return editing != null && editing.Base.Scene == scene;
        }

        private static bool LoadLevelPrefix(string sceneName, object setAtLoadingBegin, bool bUseLoadingScreen, object waitForHide, bool __runOriginal)
        {
            if (!__runOriginal)
            {
                return false;
            }
            try
            {
                if (CustomLevels.Current != null && TestReturn == null && !(sceneName == MainMenuScene && setAtLoadingBegin.ToString() == "PartyLobby"))
                {
                    EndCurrent();
                }
                if (CustomLevels.Current != null && sceneName == MainMenuScene && setAtLoadingBegin.ToString() == "PartyLobby")
                {
                    if (TestReturn != null)
                    {
                        LevelFile back = TestReturn;
                        TestReturn = null;
                        host.Log.Info("custom level test over; back to the editor");
                        CoreBehaviour.Post(() => Launch(back, true));
                        return false;
                    }
                    host.Log.Info("custom level over; back to the main menu");
                    CoreBehaviour.Post(ToMainMenu);
                    return false;
                }
                if (CustomLevels.Current != null && TestReturn != null && sceneName == MainMenuScene)
                {
                    LevelFile back = TestReturn;
                    TestReturn = null;
                    host.Log.Info("custom level test quit; back to the editor");
                    CoreBehaviour.Post(() => Launch(back, true));
                    return false;
                }
                if (!IsCustomScene(sceneName))
                {
                    return true;
                }
                Type messenger = R.Need("ServerMessenger");
                R.SCall(R.Need("Team17.Online.ServerUserSystem"), "LockEngagement");
                Type invite = R.T("InviteMonitor");
                if (invite != null)
                {
                    R.SCall(invite, "SwitchHandlerType", R.Enum("InviteMonitor+HandlerType", "None"));
                }
                object message = R.SGet(messenger, "m_LevelLoadByName");
                R.Call(message, "Initialise", setAtLoadingBegin, waitForHide, sceneName, bUseLoadingScreen);
                object server = R.SGet(messenger, "m_LocalServer");
                FieldInfo deferred = AccessTools.Field(messenger, "m_deferredLoadLevelState");
                if (server != null)
                {
                    R.Call(server, "BroadcastMessageToAll", R.Enum("Team17.Online.Multiplayer.Messaging.MessageType", "LevelLoadByName"), message, true);
                    deferred.SetValue(null, Enum.Parse(deferred.FieldType, "eInvalid"));
                }
                else
                {
                    deferred.SetValue(null, Enum.Parse(deferred.FieldType, "eLoadByName"));
                }
                host.Log.Info("custom level: loading " + sceneName + " by name");
                return false;
            }
            catch (Exception e)
            {
                host.Log.Error("custom level load hook: " + Events.Describe(e));
                return true;
            }
        }

        private static void LoadByNamePrefix(object message, bool __runOriginal)
        {
            if (!__runOriginal)
            {
                return;
            }
            try
            {
                string scene = R.Get(message, "m_Scene") as string;
                if (scene == null || !IsCustomScene(scene))
                {
                    return;
                }
                BaseKitchen kitchen = BaseKitchens.Find(scene);
                object session = R.SCall(R.Need("GameUtils"), "GetGameSession");
                if (kitchen != null && (session == null || (int)R.Get(session, "DLC") != kitchen.Dlc))
                {
                    Type flowType = R.T("T17FrontendFlow");
                    object flow = flowType == null ? null : R.SGet(flowType, "Instance");
                    if (flow != null && (flow as UnityEngine.Object) != null)
                    {
                        object fresh = R.Call(flow, "StartEmptySession", R.Enum("GameSession+GameType", "Cooperative"), kitchen.Dlc);
                        if (fresh != null)
                        {
                            R.Set(R.Get(fresh, "TypeSettings"), "WorldMapScene", MainMenuScene);
                        }
                    }
                }
            }
            catch (Exception e)
            {
                host.Log.Error("custom level session hook: " + Events.Describe(e));
            }
        }

        private static void LoadByNamePostfix(object message)
        {
            try
            {
                string scene = R.Get(message, "m_Scene") as string;
                if (scene == null || !IsCustomScene(scene))
                {
                    return;
                }
                object session = R.SCall(R.Need("GameUtils"), "GetGameSession");
                if (session == null)
                {
                    host.Log.Warn("custom level: no game session for " + scene);
                    return;
                }
                int players = Math.Max(1, Users().Count);
                object variant = BaseKitchens.VariantFor(scene, players);
                if (variant == null)
                {
                    host.Log.Warn("custom level: " + scene + " is in no scene directory");
                    return;
                }
                LevelFile armed = CustomLevels.Pending;
                object copy = R.Clone(variant);
                if (armed != null && armed.Base.Scene == scene && editing == null)
                {
                    R.Set(copy, "LevelConfig", LevelConfigs.Build(R.Get(variant, "LevelConfig"), armed, BaseKitchens.Find(scene), host.Log));
                }
                object settings = Activator.CreateInstance(R.Need("GameSession+GameLevelSettings"));
                R.Set(settings, "SceneDirectoryVarientEntry", copy);
                R.Set(session, "LevelSettings", settings);
            }
            catch (Exception e)
            {
                host.Log.Error("custom level settings hook: " + Events.Describe(e));
            }
        }

        private static void LevelIdPostfix(ref int __result)
        {
            if (__result >= 0 || (CustomLevels.Current == null && CustomLevels.Pending == null))
            {
                return;
            }
            try
            {
                BaseKitchen kitchen = BaseKitchens.Find(SceneManager.GetActiveScene().name);
                if (kitchen != null)
                {
                    __result = kitchen.Index;
                }
            }
            catch (Exception)
            {
            }
        }

        private static void ResultsTitlePostfix(object __instance)
        {
            LevelFile level = CustomLevels.Current ?? CustomLevels.Pending;
            if (level == null || string.IsNullOrEmpty(level.Name))
            {
                return;
            }
            try
            {
                R.Call(R.Get(__instance, "m_levelTitleText"), "SetNonLocalizedText", level.Name);
            }
            catch (Exception e)
            {
                host.Log.Warn("custom level results title: " + Events.Describe(e));
            }
        }

        private static void BlockInputPostfix(ref bool __result)
        {
            if (__result && LevelEditor.BlocksInput)
            {
                __result = false;
            }
        }

        private static bool BlockValuePrefix(ref float __result)
        {
            if (LevelEditor.BlocksInput)
            {
                __result = 0f;
                return false;
            }
            return true;
        }

        private static void DropCutsceneOutro(string scene)
        {
            Type outro = R.T("CutsceneOutroFlowroutineBase");
            if (outro == null)
            {
                return;
            }
            foreach (UnityEngine.Object c in UnityEngine.Object.FindObjectsOfType(outro))
            {
                UnityEngine.Object.Destroy(c);
                host.Log.Info("custom level: " + scene + " ends on the results screen instead of its outro cutscene");
            }
        }

        private static void SkipCutscenePostfix(object __instance)
        {
            if (CustomLevels.Current == null && CustomLevels.Pending == null)
            {
                return;
            }
            try
            {
                R.Set(__instance, "m_skipped", true);
                host.Log.Info("custom level: skipping " + SceneManager.GetActiveScene().name + "'s cutscene");
            }
            catch (Exception e)
            {
                host.Log.Warn("custom level: could not skip the cutscene: " + Events.Describe(e));
            }
        }

        private static bool StartFlowPrefix()
        {
            if (editing != null && SceneManager.GetActiveScene().name == editing.Base.Scene)
            {
                host.Log.Info("level editor: the round is held");
                LevelEditor.RoundHeld();
                return false;
            }
            return true;
        }

        private static bool SkipInCustomLevel()
        {
            return CustomLevels.Current == null && CustomLevels.Pending == null && editing == null;
        }

        private static bool SkipProgressInCustomLevel()
        {
            return CustomLevels.Current == null && CustomLevels.Pending == null;
        }

        internal static void OnSceneLoaded(Scene scene)
        {
            string name = scene.name;
            if (name == "Loading")
            {
                return;
            }
            InstructionsPopup.OnSceneLoaded();
            EndCurrent();
            LevelEditor.OnSceneLeft();
            if (name.StartsWith(MainMenuScene, StringComparison.Ordinal))
            {
                if (pendingAtMenu == null)
                {
                    editing = null;
                }
                if (TestReturn == null)
                {
                    CustomLevels.Disarm();
                }
                return;
            }
            if (editing != null && editing.Base.Scene == name)
            {
                CoreBehaviour.Post(() => LevelEditor.Begin(editing));
                return;
            }
            LevelFile armed = CustomLevels.TakeArmed(name);
            if (armed == null)
            {
                return;
            }
            if (!AddonsReady(armed, false))
            {
                CustomLevels.Disarm();
                CoreBehaviour.Post(ToMainMenu);
                return;
            }
            try
            {
                KitchenScan scan = KitchenScan.Run();
                ContentRuntime.BeforeLayout(scan);
                ContentRuntime.LevelMovement(armed.Layout.Movement);
                List<string> problems = LayoutApplier.Apply(armed, scan);
                host.Log.Info("custom level " + armed.Id + " built on " + name + ": " + armed.Layout.Place.Count + " placed, " + armed.Layout.Remove.Count + " removed, " + problems.Count + " problem(s)");
                foreach (string p in problems)
                {
                    host.Log.Warn("custom level " + armed.Id + ": " + p);
                }
                DropCutsceneOutro(name);
                CustomLevels.SetCurrent(armed);
                int players = Users().Count;
                Func<int> swofty = CustomLevels.SwoftyPlayers;
                Type status = R.T("ConnectionStatus");
                bool online = status != null && (bool)R.SCall(status, "IsInSession") && RemoteUsers() > 0;
                Send(LevelInbox.LevelStarted(armed.Id, online, players, swofty == null ? players - RemoteUsers() : swofty()));
            }
            catch (Exception e)
            {
                host.Log.Error("custom level " + armed.Id + " could not be built: " + Events.Describe(e));
            }
        }
    }
}
