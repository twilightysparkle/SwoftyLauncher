using System;
using System.Collections.Generic;
using System.Reflection;
using HarmonyLib;
using UnityEngine;

namespace Swofty.Overcooked2.Core
{
    internal static class OnlineLevels
    {
        internal const string ConfirmTitle = "Custom level";
        internal const string ConfirmBody = "Some players aren't on Swofty Launcher. Things may break.";
        private const float AckTimeout = 15f;
        private const float ResendAfter = 3f;
        private const int MaxSends = 3;
        private const int MaxPacketsPerTick = 8;

        private static CoreHost host;
        private static bool bypass;
        private static HeldLoad held;
        private static string confirmedSha;
        private static PendingConfirm confirm;
        private static readonly LevelReceiver<LevelFile> receiver = new LevelReceiver<LevelFile>(CustomLevels.Parse);
        private static ulong clientLobby;
        private static readonly PacketStore packets = new PacketStore();
        private static string sentSha;
        private static string sentJson;
        private static readonly Dictionary<ulong, Sent> sends = new Dictionary<ulong, Sent>();
        private static Blocked blocked;
        private static int blockedRound;
        private static string blockedSeen;
        private static string ackSet;
        private static List<AddonRef> required = new List<AddonRef>();
        private static LevelFile pendingSeen;
        private static LevelEnvelope pendingEnvelope;

        private sealed class Blocked
        {
            internal LevelEnvelope Envelope;
            internal List<AddonRef> Required;
            internal bool Ready;
        }

        private sealed class Sent
        {
            internal int Count;
            internal float At;
        }

        private sealed class HeldLoad
        {
            internal MethodBase Original;
            internal object[] Args;
            internal string Scene;
            internal string Sha;
            internal LevelEnvelope Envelope;
            internal float Since;
            internal bool Custom;
            internal bool AskedConfirm;
            internal bool Dropped;
        }

        private sealed class PendingConfirm
        {
            internal string Body;
            internal Action OnConfirm;
            internal Action OnCancel;
        }

        internal static void Install(Harmony harmony, CoreHost coreHost)
        {
            host = coreHost;
            CustomLevels.Armed += OnArmed;
            CustomLevels.SwoftyPlayers = SwoftyPlayers;
            OnlinePresence.AddonsChanged += OnAddonsChanged;
            Type server = AccessTools.TypeByName("ServerMessenger");
            Type utils = AccessTools.TypeByName("NetworkUtils");
            int patched = 0;
            if (server != null)
            {
                foreach (MethodInfo m in AccessTools.GetDeclaredMethods(server))
                {
                    if (m.Name != "LoadLevel" || !m.IsStatic)
                    {
                        continue;
                    }
                    ParameterInfo[] ps = m.GetParameters();
                    if (ps.Length > 0 && ps[0].ParameterType == typeof(string))
                    {
                        harmony.Patch(m, prefix: First(nameof(LoadByNamePrefix)));
                        patched++;
                    }
                    else if (ps.Length > 1 && ps[0].ParameterType == typeof(uint))
                    {
                        harmony.Patch(m, prefix: First(nameof(LoadByIndexPrefix)));
                        patched++;
                    }
                }
            }
            MethodInfo byName = utils == null ? null : AccessTools.Method(utils, "LevelLoadByName");
            MethodInfo byIndex = utils == null ? null : AccessTools.Method(utils, "LevelLoadByIndex");
            if (byName != null)
            {
                harmony.Patch(byName, prefix: new HarmonyMethod(typeof(OnlineLevels), nameof(ClientByNamePrefix)));
                patched++;
            }
            if (byIndex != null)
            {
                harmony.Patch(byIndex, prefix: new HarmonyMethod(typeof(OnlineLevels), nameof(ClientByIndexPrefix)));
                patched++;
            }
            if (patched < 4)
            {
                host.Log.Warn("custom levels online: only " + patched + " of 4 level load hooks found");
            }
            if (!Steam.CanSendPackets)
            {
                host.Log.Warn("no Steam P2P access; custom levels over " + LevelShare.MaxInlineBytes + " bytes can't be played online");
            }
        }

        private static HarmonyMethod First(string name)
        {
            HarmonyMethod m = new HarmonyMethod(typeof(OnlineLevels), name);
            m.priority = Priority.High;
            return m;
        }

        internal static void BeforePlay(LevelFile level, Action start)
        {
            if (!AddonsAllowed(CustomLevels.ToJson(level)))
            {
                return;
            }
            List<GateMember> members = OnlinePresence.GateMembers();
            int missing = LevelGate.NotOnSwofty(members);
            if ((!OnlinePresence.IsHost && OnlinePresence.LobbyId != 0) || missing == 0)
            {
                start();
                return;
            }
            string json = CustomLevels.ToJson(level);
            string sha = LevelShare.Sha256(json);
            string id = SafeId(json);
            Ask(ConfirmBody, () =>
            {
                confirmedSha = sha;
                host.Log.Info("custom level " + id + ": host chose Play anyway with " + missing + " player(s) not on Swofty Launcher");
                start();
            }, () =>
            {
                Refused(id, LevelGate.RefusalForMissing(missing), false);
            });
        }

        internal static bool AddonsAllowed(string json)
        {
            if (OnlinePresence.LobbyId != 0 && !OnlinePresence.IsHost)
            {
                return true;
            }
            LevelEnvelope env = SafeEnvelope(json);
            if (env == null || env.Addons.Count == 0)
            {
                return true;
            }
            List<AddonRef> need = AddonCheck.Required(env.Addons, OnlinePresence.LocalAddons);
            AddonVerdict verdict = AddonCheck.Check(need, OnlinePresence.AddonPlayers());
            if (verdict.Ok)
            {
                if (blocked != null && blocked.Envelope.Id == env.Id)
                {
                    blocked = null;
                    if (OnlinePresence.IsHost)
                    {
                        Data().Set(LevelShare.BlockedKey, string.Empty);
                    }
                }
                return true;
            }
            host.Log.Warn("custom level " + env.Id + " refused: " + verdict.Reason);
            CustomLevels.Disarm();
            LevelRunner.Send(LevelInbox.LevelRefused(env.Id, verdict.Reason));
            if (verdict.NotOnSwofty.Count > 0)
            {
                if (OnlinePresence.IsHost)
                {
                    Unshare(Data());
                }
                Dialogs.Message(AddonCheck.RefusedTitle, verdict.Dialog);
                return false;
            }
            Dialogs.Message(AddonCheck.MissingTitle, verdict.Dialog);
            blocked = new Blocked();
            blocked.Envelope = env;
            blocked.Required = need;
            if (OnlinePresence.IsHost)
            {
                ILobbyData data = Data();
                Share(data, json);
                blockedRound++;
                data.Set(LevelShare.BlockedKey, AddonCheck.BlockedValue(blockedRound, env.Id));
            }
            return false;
        }

        internal static bool HasMissing(List<AddonRef> has, bool onSwofty)
        {
            return onSwofty && required.Count > 0 && AddonCheck.Missing(required, has).Count > 0;
        }

        private static void OnAddonsChanged()
        {
            if (receiver.Sha != null && (receiver.Level == null || receiver.Error != null))
            {
                receiver.Reset();
            }
        }

        private static void OnArmed(LevelFile level)
        {
            if (!OnlinePresence.IsHost)
            {
                return;
            }
            try
            {
                string sha = Share(Data(), CustomLevels.ToJson(level));
                host.Log.Info("published the armed custom level to the lobby (sha " + Short(sha) + ")");
            }
            catch (Exception e)
            {
                host.Log.Warn("could not publish the custom level to the lobby: " + Events.Brief(e));
            }
        }

        private static bool LoadByNamePrefix(string sceneName, object[] __args, MethodBase __originalMethod, bool __runOriginal)
        {
            if (!__runOriginal)
            {
                return false;
            }
            return HostLoad(sceneName, __originalMethod, __args);
        }

        private static bool LoadByIndexPrefix(uint uLevelIndex, uint players, object[] __args, MethodBase __originalMethod, bool __runOriginal)
        {
            if (!__runOriginal)
            {
                return false;
            }
            if (bypass || !OnlinePresence.IsHost)
            {
                return true;
            }
            return HostLoad(SceneForIndex(uLevelIndex, (int)players), __originalMethod, __args);
        }

        private static bool HostLoad(string scene, MethodBase original, object[] args)
        {
            if (bypass || !OnlinePresence.IsHost || held != null)
            {
                return true;
            }
            LevelEnvelope custom = null;
            try
            {
                ILobbyData data = Data();
                LevelFile pending = CustomLevels.Pending;
                string json = pending == null ? null : CustomLevels.ToJson(pending);
                LevelEnvelope env = json == null ? null : LevelEnvelope.Parse(json);
                HeldLoad load = new HeldLoad();
                load.Original = original;
                load.Args = (object[])args.Clone();
                load.Scene = scene;
                load.Since = Time.realtimeSinceStartup;
                if (env != null && env.Scene == scene)
                {
                    if (!AddonsAllowed(json))
                    {
                        return false;
                    }
                    custom = env;
                    load.Custom = true;
                    load.Envelope = env;
                    load.Sha = LevelShare.Sha256(json);
                    SharedLevel shared = LevelShare.Read(data);
                    if (shared.State != SharedLevelState.Ready || shared.Sha != load.Sha)
                    {
                        Share(data, json);
                        host.Log.Info("published custom level " + env.Id + " to the lobby (sha " + Short(load.Sha) + ")");
                    }
                }
                else
                {
                    SharedLevel shared = LevelShare.Read(data);
                    if (shared.State != SharedLevelState.None)
                    {
                        string was = shared.State == SharedLevelState.Ready ? SceneOf(shared.Json) : null;
                        Unshare(data);
                        host.Log.Info("cleared the custom level from the lobby before loading " + scene);
                        if (was != null && was != scene)
                        {
                            return true;
                        }
                    }
                    load.Sha = string.Empty;
                }
                Verdict verdict = Evaluate(load);
                if (verdict != Verdict.Wait)
                {
                    return verdict == Verdict.Go;
                }
                held = load;
                host.Log.Info("holding the load of " + scene + " until every Swofty player has " + (load.Custom ? "the level" : "dropped the level"));
                return false;
            }
            catch (Exception e)
            {
                if (custom != null)
                {
                    host.Log.Error("could not send custom level " + custom.Id + " to the lobby: " + Events.Describe(e));
                    Refused(custom.Id, "The level couldn't be sent to the other players: " + Events.Brief(e), true);
                    return false;
                }
                host.Log.Error("custom level online check failed; loading " + scene + " as is: " + Events.Describe(e));
                return true;
            }
        }

        internal static void Tick(float now)
        {
            try
            {
                if (confirm != null)
                {
                    PendingConfirm c = confirm;
                    if (ConfirmDialog.TryShow(ConfirmTitle, c.Body, "Play anyway", c.OnConfirm, c.OnCancel))
                    {
                        confirm = null;
                    }
                }
                SendMissing();
                UpdateRequired();
                if (held != null)
                {
                    HeldLoad load = held;
                    if (OnlinePresence.LobbyId == 0 || !OnlinePresence.IsHost)
                    {
                        host.Log.Warn("the lobby closed while a load was held; loading " + load.Scene);
                        Release(load);
                    }
                    else if (!load.Dropped && Evaluate(load) == Verdict.Go)
                    {
                        Release(load);
                    }
                }
                ClientRefresh();
            }
            catch (Exception e)
            {
                host.Log.Warn("custom levels online: " + Events.Describe(e));
            }
        }

        private enum Verdict
        {
            Go,
            Wait,
            Dropped,
        }

        private static Verdict Evaluate(HeldLoad load)
        {
            List<GateMember> members = OnlinePresence.GateMembers();
            if (load.Custom && confirmedSha != load.Sha)
            {
                int missing = LevelGate.NotOnSwofty(members);
                if (missing > 0)
                {
                    if (!load.AskedConfirm)
                    {
                        load.AskedConfirm = true;
                        Ask(ConfirmBody, () =>
                        {
                            confirmedSha = load.Sha;
                            load.Since = Time.realtimeSinceStartup;
                            host.Log.Info("custom level " + load.Envelope.Id + ": host chose Play anyway with " + missing + " player(s) not on Swofty Launcher");
                        }, () =>
                        {
                            Drop(load);
                            Refused(load.Envelope.Id, LevelGate.RefusalForMissing(missing), false);
                        });
                    }
                    return load.Dropped ? Verdict.Dropped : Verdict.Wait;
                }
            }
            GateResult gate = LevelGate.Check(members, load.Sha);
            if (gate.State == GateState.Failed)
            {
                Drop(load);
                Refused(load.Custom ? load.Envelope.Id : string.Empty, gate.Reason, true);
                return Verdict.Dropped;
            }
            if (gate.State == GateState.Waiting)
            {
                if (Time.realtimeSinceStartup - load.Since < AckTimeout)
                {
                    return Verdict.Wait;
                }
                if (load.Custom)
                {
                    Drop(load);
                    Refused(load.Envelope.Id, string.Join(", ", gate.Waiting.ToArray()) + " didn't get the level in time", true);
                    return Verdict.Dropped;
                }
                host.Log.Warn(string.Join(", ", gate.Waiting.ToArray()) + " didn't confirm the level was dropped; loading " + load.Scene + " anyway");
            }
            if (load.Custom)
            {
                Started(load.Envelope.Id);
            }
            return Verdict.Go;
        }

        private static void Release(HeldLoad load)
        {
            if (held == load)
            {
                held = null;
            }
            bypass = true;
            try
            {
                load.Original.Invoke(null, load.Args);
                host.Log.Info("sent the held load of " + load.Scene);
            }
            catch (Exception e)
            {
                host.Log.Error("the held load of " + load.Scene + " failed: " + Events.Describe(e));
            }
            finally
            {
                bypass = false;
            }
        }

        private static void Drop(HeldLoad load)
        {
            load.Dropped = true;
            if (held == load)
            {
                held = null;
            }
            host.Log.Info("dropped the load of " + load.Scene);
        }

        private static void Refused(string id, string reason, bool tell)
        {
            host.Log.Warn("custom level " + id + " refused: " + reason);
            try
            {
                CustomLevels.Disarm();
                if (OnlinePresence.IsHost)
                {
                    Unshare(Data());
                }
            }
            catch (Exception e)
            {
                host.Log.Warn("could not clear the custom level: " + Events.Brief(e));
            }
            if (tell)
            {
                Dialogs.Message(ConfirmTitle, reason);
            }
            LevelRunner.Send(LevelInbox.LevelRefused(id, reason));
        }

        private static void UpdateRequired()
        {
            List<AddonRef> now = new List<AddonRef>();
            if (OnlinePresence.LobbyId == 0 || OnlinePresence.IsHost)
            {
                LevelFile pending = CustomLevels.Pending;
                if (pending != pendingSeen)
                {
                    pendingSeen = pending;
                    pendingEnvelope = pending == null ? null : SafeEnvelope(CustomLevels.ToJson(pending));
                }
                LevelEnvelope env = pendingEnvelope;
                if (env != null && blocked != null && blocked.Envelope.Id != env.Id)
                {
                    blocked = null;
                }
                if (env != null && env.Addons.Count > 0)
                {
                    now = AddonCheck.Required(env.Addons, OnlinePresence.LocalAddons);
                }
                else if (blocked != null)
                {
                    now = blocked.Required;
                    bool ready = AddonCheck.Check(now, OnlinePresence.AddonPlayers()).Ok;
                    if (ready && !blocked.Ready)
                    {
                        host.Log.Info("every player has the addons for " + blocked.Envelope.Id + " now; the host can start it again");
                    }
                    blocked.Ready = ready;
                }
            }
            else if (receiver.Envelope != null && receiver.Envelope.Addons.Count > 0)
            {
                MemberInfo owner = OnlinePresence.Host();
                now = AddonCheck.Required(receiver.Envelope.Addons, owner == null ? null : owner.Addons);
            }
            required = now;
        }

        private static string Share(ILobbyData data, string json)
        {
            if (!LevelShare.Fits(json) && !Steam.CanSendPackets)
            {
                throw new InvalidOperationException("the level is over " + LevelShare.MaxInlineBytes + " bytes and this game has no Steam P2P access");
            }
            string sha = LevelShare.Publish(data, json);
            if (sha != sentSha)
            {
                sentSha = sha;
                sentJson = LevelShare.Fits(json) ? null : json;
                sends.Clear();
            }
            SendMissing();
            return sha;
        }

        private static void Unshare(ILobbyData data)
        {
            LevelShare.Clear(data);
            data.Set(LevelShare.BlockedKey, string.Empty);
            blocked = null;
            sentSha = null;
            sentJson = null;
            sends.Clear();
        }

        private static void SendMissing()
        {
            if (sentJson == null || !OnlinePresence.IsHost)
            {
                return;
            }
            float now = Time.realtimeSinceStartup;
            byte[] packet = null;
            foreach (MemberInfo m in OnlinePresence.Members)
            {
                string failure;
                if (m.IsLocal || m.Fake || m.Core == null || LevelShare.IsAckFor(m.Ack, sentSha, out failure))
                {
                    continue;
                }
                Sent sent;
                if (!sends.TryGetValue(m.SteamId, out sent))
                {
                    sent = new Sent();
                    sends[m.SteamId] = sent;
                }
                else if (sent.Count >= MaxSends || now - sent.At < ResendAfter)
                {
                    continue;
                }
                sent.Count++;
                sent.At = now;
                if (packet == null)
                {
                    packet = LevelPacket.Encode(sentSha, sentJson);
                }
                bool ok = Steam.SendPacket(m.SteamId, packet, LevelPacket.Channel);
                host.Log.Info((ok ? "sent" : "Steam refused to send") + " the custom level (" + packet.Length + " bytes) to " + m.Name + " by Steam P2P");
            }
        }

        private static void ReceivePackets(ulong owner)
        {
            if (!Steam.CanSendPackets)
            {
                return;
            }
            for (int i = 0; i < MaxPacketsPerTick; i++)
            {
                ulong from;
                byte[] data = Steam.ReadPacket(LevelPacket.Channel, out from);
                if (data == null)
                {
                    return;
                }
                string sha;
                string json;
                if (from != owner)
                {
                    host.Log.Warn("ignored a level packet from " + from + ", who isn't the host");
                }
                else if (!LevelPacket.Decode(data, out sha, out json))
                {
                    host.Log.Warn("got an unreadable level packet (" + data.Length + " bytes) from the host");
                }
                else
                {
                    packets.Add(sha, json);
                    host.Log.Info("got the custom level (" + data.Length + " bytes, sha " + Short(sha) + ") from the host by Steam P2P");
                }
            }
        }

        private static void Started(string id)
        {
            int players;
            int swofty;
            Chalkboard.CountPlayers(out players, out swofty);
            host.Log.Info("custom level " + id + " starts online: " + swofty + " of " + players + " player(s) on Swofty Launcher");
        }

        private static int SwoftyPlayers()
        {
            int players;
            int swofty;
            Chalkboard.CountPlayers(out players, out swofty);
            return swofty;
        }

        private static void Ask(string body, Action onConfirm, Action onCancel)
        {
            PendingConfirm c = new PendingConfirm();
            c.Body = body;
            c.OnConfirm = onConfirm;
            c.OnCancel = onCancel;
            confirm = c;
        }

        private static void ClientRefresh()
        {
            ulong lobby = OnlinePresence.LobbyId;
            if (lobby != clientLobby)
            {
                clientLobby = lobby;
                receiver.Reset();
                packets.Clear();
                blocked = null;
                blockedSeen = null;
                ackSet = null;
            }
            if (lobby == 0 || OnlinePresence.IsHost)
            {
                return;
            }
            ReceivePackets(Steam.Owner(lobby));
            string had = receiver.Sha;
            string ack;
            ILobbyData data = Data();
            bool changed = receiver.Update(data, packets.Get, out ack);
            List<AddonGap> gaps = GuestGaps();
            string want = AddonCheck.GuestAck(receiver.Waiting, receiver.Sha, receiver.Level != null, receiver.Error, gaps);
            if (want != null && want != ackSet)
            {
                OnlinePresence.SetAck(want);
                ackSet = want;
            }
            GuestBlocked(data.Get(LevelShare.BlockedKey), gaps);
            if (!changed)
            {
                return;
            }
            if (receiver.Sha == null)
            {
                if (receiver.Waiting != null)
                {
                    host.Log.Info("waiting for the host's custom level (sha " + Short(receiver.Waiting) + ") by Steam P2P");
                }
                else if (had != null)
                {
                    host.Log.Info("the host dropped the custom level");
                }
            }
            else if (receiver.Level != null)
            {
                host.Log.Info("got custom level " + receiver.Envelope.Id + " (" + receiver.Envelope.Name + ") from the host, sha " + Short(receiver.Sha));
            }
            else
            {
                host.Log.Warn("can't use the host's custom level: " + receiver.Error);
            }
        }

        private static List<AddonGap> GuestGaps()
        {
            LevelEnvelope env = receiver.Envelope;
            if (env == null || env.Addons.Count == 0)
            {
                return new List<AddonGap>();
            }
            MemberInfo owner = OnlinePresence.Host();
            return AddonCheck.Missing(AddonCheck.Required(env.Addons, owner == null ? null : owner.Addons), OnlinePresence.LocalAddons);
        }

        private static void GuestBlocked(string value, List<AddonGap> gaps)
        {
            if (string.IsNullOrEmpty(value) || value == blockedSeen)
            {
                return;
            }
            LevelEnvelope env = receiver.Envelope;
            if (env == null || env.Id != AddonCheck.BlockedLevel(value))
            {
                return;
            }
            blockedSeen = value;
            if (gaps.Count == 0)
            {
                return;
            }
            MemberInfo owner = OnlinePresence.Host();
            host.Log.Warn("the host can't start " + env.Id + ": this machine is missing " + gaps.Count + " addon(s)");
            Dialogs.Message(AddonCheck.MissingTitle, AddonCheck.GuestDialog(owner == null ? null : owner.Name, env.Name, gaps));
            LevelRunner.Send(AddonCheck.NeedAddons(env.Id, gaps));
        }

        private static bool ClientByNamePrefix(object message)
        {
            ClientLoad(Traverse.Create(message).Field("m_Scene").GetValue() as string);
            return true;
        }

        private static bool ClientByIndexPrefix(object message)
        {
            if (OnlinePresence.LobbyId == 0 || OnlinePresence.IsHost)
            {
                return true;
            }
            Traverse t = Traverse.Create(message);
            ClientLoad(SceneForIndex((uint)t.Field("LevelIndex").GetValue(), (int)(uint)t.Field("Players").GetValue()));
            return true;
        }

        private static void ClientLoad(string scene)
        {
            if (OnlinePresence.LobbyId == 0 || OnlinePresence.IsHost || string.IsNullOrEmpty(scene))
            {
                return;
            }
            try
            {
                ClientRefresh();
                LevelFile level = receiver.LevelFor(scene);
                if (level != null)
                {
                    CustomLevels.Arm(level);
                    host.Log.Info("armed the host's custom level " + receiver.Envelope.Id + " for " + scene);
                    Started(receiver.Envelope.Id);
                }
                else if (CustomLevels.Pending != null)
                {
                    CustomLevels.Disarm();
                    host.Log.Info("the host loads " + scene + " without a custom level; disarmed");
                }
            }
            catch (Exception e)
            {
                host.Log.Error("could not arm the host's custom level for " + scene + ": " + Events.Describe(e));
            }
        }

        private static string SceneForIndex(uint index, int players)
        {
            try
            {
                Type utils = AccessTools.TypeByName("GameUtils");
                object session = AccessTools.Method(utils, "GetGameSession").Invoke(null, null);
                object progress = Traverse.Create(session).Property("Progress").GetValue();
                object directory = Traverse.Create(progress).Method("GetSceneDirectory").GetValue();
                Array scenes = (Array)Traverse.Create(directory).Field("Scenes").GetValue();
                object entry = scenes.GetValue((int)index);
                object variant = Traverse.Create(entry).Method("GetSceneVarient", new object[] { players }).GetValue();
                return variant == null ? null : Traverse.Create(variant).Field("SceneName").GetValue() as string;
            }
            catch (Exception)
            {
                return null;
            }
        }

        private static ILobbyData Data()
        {
            return new SteamLobbyData(OnlinePresence.LobbyId);
        }

        private static string SafeId(string json)
        {
            try
            {
                return LevelEnvelope.Parse(json).Id;
            }
            catch (FormatException)
            {
                return string.Empty;
            }
        }

        private static LevelEnvelope SafeEnvelope(string json)
        {
            try
            {
                return json == null ? null : LevelEnvelope.Parse(json);
            }
            catch (FormatException)
            {
                return null;
            }
        }

        private static string SceneOf(string json)
        {
            try
            {
                return LevelEnvelope.Parse(json).Scene;
            }
            catch (FormatException)
            {
                return null;
            }
        }

        private static string Short(string sha)
        {
            return string.IsNullOrEmpty(sha) || sha.Length < 12 ? sha : sha.Substring(0, 12);
        }
    }
}
