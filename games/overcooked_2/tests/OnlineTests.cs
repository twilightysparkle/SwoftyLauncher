using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using Swofty.Overcooked2.Core;
using Xunit;

namespace Swofty.Overcooked2.Tests
{
    public class OnlineTests : HostTest
    {
        private sealed class FakeLobby : ILobbyData
        {
            internal readonly Dictionary<string, string> Values = new Dictionary<string, string>();
            internal readonly List<string> Writes = new List<string>();
            internal string Refuse;

            public string Get(string key)
            {
                string v;
                return Values.TryGetValue(key, out v) ? v : string.Empty;
            }

            public bool Set(string key, string value)
            {
                int total = Encoding.UTF8.GetByteCount(key + (value ?? string.Empty));
                foreach (KeyValuePair<string, string> kv in Values)
                {
                    total += kv.Key == key ? 0 : Encoding.UTF8.GetByteCount(kv.Key + kv.Value);
                }
                if (key == Refuse || total > 8192)
                {
                    return false;
                }
                Writes.Add(key);
                if (string.IsNullOrEmpty(value))
                {
                    Values.Remove(key);
                }
                else
                {
                    Values[key] = value;
                }
                return true;
            }

            internal FakeLobby Copy()
            {
                FakeLobby c = new FakeLobby();
                foreach (KeyValuePair<string, string> kv in Values)
                {
                    c.Values[kv.Key] = kv.Value;
                }
                return c;
            }
        }

        private sealed class Parsed
        {
            internal string Json;
        }

        public OnlineTests()
        {
            Lobby.ResetForTests();
        }

        private static string Level(string id, string scene, int padding)
        {
            return "{\"schema\": 1, \"game\": \"overcooked_2\", \"id\": \"" + id + "\", \"name\": \"Pass the Plates\", \"version\": 3, \"base\": {\"scene\": \"" + scene
                + "\", \"title\": \"1-1\"}, \"layout\": {\"pad\": \"" + new string('x', padding) + "\"}}";
        }

        private static string Mixed(int length)
        {
            StringBuilder sb = new StringBuilder();
            string[] parts = { "a", "é", "日", "\U0001F373" };
            int i = 0;
            while (sb.Length < length)
            {
                sb.Append(parts[i++ % parts.Length]);
            }
            return sb.ToString();
        }

        [Fact]
        public void ASmallLevelGoesInTheLobbyWithItsSha()
        {
            FakeLobby lobby = new FakeLobby();
            string json = Level("a1b2c3d4e5f6", "s_dynamic_stage_01", 100);

            string sha = LevelShare.Publish(lobby, json);
            SharedLevel read = LevelShare.Read(lobby);

            Assert.Equal(json, lobby.Get(LevelShare.LevelKey));
            Assert.Equal(sha, lobby.Get(LevelShare.ShaKey));
            Assert.Equal(LevelShare.ShaKey, lobby.Writes.Last());
            Assert.Equal(64, sha.Length);
            Assert.Equal(SharedLevelState.Ready, read.State);
            Assert.Equal(json, read.Json);
            Assert.Equal(sha, read.Sha);
        }

        [Fact]
        public void ABigLevelLeavesOnlyItsShaInTheLobby()
        {
            FakeLobby lobby = new FakeLobby();
            LevelShare.Publish(lobby, Level("aaaaaaaaaaaa", "s1", 100));
            string json = Level("a1b2c3d4e5f6", "s_dynamic_stage_01", 500 * 1024);

            string sha = LevelShare.Publish(lobby, json);
            SharedLevel read = LevelShare.Read(lobby);

            Assert.False(LevelShare.Fits(json));
            Assert.Equal(string.Empty, lobby.Get(LevelShare.LevelKey));
            Assert.Equal(SharedLevelState.Remote, read.State);
            Assert.Equal(sha, read.Sha);
            Assert.Null(read.Json);
        }

        [Fact]
        public void TamperedOrShalessDataIsNotReady()
        {
            FakeLobby lobby = new FakeLobby();
            LevelShare.Publish(lobby, Level("a1b2c3d4e5f6", "s1", 300));

            FakeLobby noSha = lobby.Copy();
            noSha.Values.Remove(LevelShare.ShaKey);
            FakeLobby tampered = lobby.Copy();
            tampered.Values[LevelShare.LevelKey] = "x" + tampered.Values[LevelShare.LevelKey].Substring(1);

            Assert.Equal(SharedLevelState.Incomplete, LevelShare.Read(noSha).State);
            Assert.Equal(SharedLevelState.Incomplete, LevelShare.Read(tampered).State);
            Assert.Equal(SharedLevelState.None, LevelShare.Read(new FakeLobby()).State);
        }

        [Fact]
        public void ClearRemovesEverything()
        {
            FakeLobby lobby = new FakeLobby();
            LevelShare.Publish(lobby, Level("a1b2c3d4e5f6", "s1", 2000));

            LevelShare.Clear(lobby);

            Assert.Empty(lobby.Values);
            Assert.Equal(SharedLevelState.None, LevelShare.Read(lobby).State);
        }

        [Fact]
        public void TooBigOrRefusedLevelsThrow()
        {
            FakeLobby lobby = new FakeLobby();
            Assert.Throws<InvalidOperationException>(() => LevelShare.Publish(lobby, Level("a1b2c3d4e5f6", "s1", 1100 * 1000)));
            FakeLobby refusing = new FakeLobby();
            refusing.Refuse = LevelShare.ShaKey;
            Assert.Throws<InvalidOperationException>(() => LevelShare.Publish(refusing, Level("a1b2c3d4e5f6", "s1", 10)));
        }

        [Fact]
        public void TheLargestInlineLevelFitsBesideTheGamesOwnLobbyData()
        {
            FakeLobby lobby = new FakeLobby();
            for (int i = 0; i < 8; i++)
            {
                lobby.Set("game.key." + i, new string('g', 200));
            }
            string json = Level("a1b2c3d4e5f6", "s1", 1);
            json = Level("a1b2c3d4e5f6", "s1", LevelShare.MaxInlineBytes - Encoding.UTF8.GetByteCount(json) + 1);

            Assert.Equal(LevelShare.MaxInlineBytes, Encoding.UTF8.GetByteCount(json));
            LevelShare.Publish(lobby, json);
            Assert.Equal(SharedLevelState.Ready, LevelShare.Read(lobby).State);
        }

        [Fact]
        public void PacketsCarryTheLevelAndRejectTampering()
        {
            string json = Level("a1b2c3d4e5f6", "s1", 10) + Mixed(300000);
            string sha = LevelShare.Sha256(json);
            byte[] packet = LevelPacket.Encode(sha, json);
            string gotSha;
            string gotJson;

            Assert.True(LevelPacket.Decode(packet, out gotSha, out gotJson));
            Assert.Equal(sha, gotSha);
            Assert.Equal(json, gotJson);

            packet[packet.Length - 1] ^= 1;
            Assert.False(LevelPacket.Decode(packet, out gotSha, out gotJson));
            Assert.False(LevelPacket.Decode(Encoding.UTF8.GetBytes("hello"), out gotSha, out gotJson));
            Assert.False(LevelPacket.Decode(new byte[0], out gotSha, out gotJson));
        }

        [Fact]
        public void ThePacketStoreKeepsTheLastTwoLevels()
        {
            PacketStore store = new PacketStore();
            store.Add("a", "1");
            store.Add("b", "2");
            store.Add("a", "1");
            store.Add("c", "3");

            Assert.Null(store.Get("b"));
            Assert.Equal("1", store.Get("a"));
            Assert.Equal("3", store.Get("c"));
        }

        [Fact]
        public void AcksNameTheLevelTheyAnswer()
        {
            string failure;
            Assert.True(LevelShare.IsAckFor(LevelShare.AckReady("abc"), "abc", out failure));
            Assert.Null(failure);
            Assert.False(LevelShare.IsAckFor("old", "abc", out failure));
            Assert.True(LevelShare.IsAckFor(string.Empty, string.Empty, out failure));
            Assert.False(LevelShare.IsAckFor(string.Empty, "abc", out failure));
            Assert.True(LevelShare.IsAckFor(LevelShare.AckFailed("abc", "unknown kind \"oven\"\nat 3"), "abc", out failure));
            Assert.Equal("unknown kind \"oven\" at 3", failure);
        }

        [Fact]
        public void TheGateWaitsForEverySwoftyPlayerAndIgnoresTheRest()
        {
            List<GateMember> members = new List<GateMember>
            {
                new GateMember { Name = "Me", IsLocal = true, OnSwofty = true },
                new GateMember { Name = "Alex", OnSwofty = true, Ack = "abc" },
                new GateMember { Name = "Sam", OnSwofty = true, Ack = string.Empty },
                new GateMember { Name = "Kim", OnSwofty = false },
            };

            GateResult waiting = LevelGate.Check(members, "abc");
            members[2].Ack = "abc";
            GateResult ready = LevelGate.Check(members, "abc");
            members[1].Ack = LevelShare.AckFailed("abc", "unknown kind oven");
            GateResult failed = LevelGate.Check(members, "abc");

            Assert.Equal(GateState.Waiting, waiting.State);
            Assert.Equal(new[] { "Sam" }, waiting.Waiting);
            Assert.Equal(GateState.Ready, ready.State);
            Assert.Equal(GateState.Failed, failed.State);
            Assert.Equal("Alex can't load this level: unknown kind oven", failed.Reason);
            Assert.Equal(1, LevelGate.NotOnSwofty(members));
            Assert.Equal("Two players aren't on Swofty Launcher", LevelGate.RefusalForMissing(2));
            Assert.Equal("One player isn't on Swofty Launcher", LevelGate.RefusalForMissing(1));
        }

        [Fact]
        public void TheGateForADroppedLevelWaitsForEmptyAcks()
        {
            List<GateMember> members = new List<GateMember> { new GateMember { Name = "Alex", OnSwofty = true, Ack = "abc" } };

            Assert.Equal(GateState.Waiting, LevelGate.Check(members, string.Empty).State);
            members[0].Ack = string.Empty;
            Assert.Equal(GateState.Ready, LevelGate.Check(members, string.Empty).State);
        }

        [Fact]
        public void AClientFollowsARecordedHostLobby()
        {
            FakeLobby hostSide = new FakeLobby();
            LevelReceiver<Parsed> client = new LevelReceiver<Parsed>(json => new Parsed { Json = json });
            string json = Level("a1b2c3d4e5f6", "s_dynamic_stage_01", 1000);
            string ack;

            Assert.False(client.Update(hostSide.Copy(), null, out ack));
            Assert.Equal(string.Empty, ack);

            string sha = LevelShare.Publish(hostSide, json);
            FakeLobby tampered = hostSide.Copy();
            tampered.Values[LevelShare.LevelKey] = json.Replace("Pass", "Fail");
            Assert.False(client.Update(tampered, null, out ack));
            Assert.Null(ack);

            Assert.True(client.Update(hostSide.Copy(), null, out ack));
            Assert.Equal(sha, ack);
            Assert.Equal(json, client.LevelFor("s_dynamic_stage_01").Json);
            Assert.Null(client.LevelFor("s_dynamic_stage_02"));
            Assert.Equal("a1b2c3d4e5f6", client.Envelope.Id);
            Assert.False(client.Update(hostSide.Copy(), null, out ack));

            List<GateMember> members = new List<GateMember> { new GateMember { Name = "Client", OnSwofty = true, Ack = sha } };
            Assert.Equal(GateState.Ready, LevelGate.Check(members, sha).State);

            LevelShare.Clear(hostSide);
            Assert.True(client.Update(hostSide.Copy(), null, out ack));
            Assert.Equal(string.Empty, ack);
            Assert.Null(client.LevelFor("s_dynamic_stage_01"));
        }

        [Fact]
        public void AClientWaitsForABigLevelsPacketAndDropsTheOldLevel()
        {
            FakeLobby hostSide = new FakeLobby();
            PacketStore store = new PacketStore();
            LevelReceiver<Parsed> client = new LevelReceiver<Parsed>(json => new Parsed { Json = json });
            string small = Level("aaaaaaaaaaaa", "s1", 100);
            string big = Level("bbbbbbbbbbbb", "s1", 200 * 1024);
            string ack;
            LevelShare.Publish(hostSide, small);
            Assert.True(client.Update(hostSide.Copy(), store.Get, out ack));
            Assert.NotNull(client.LevelFor("s1"));

            string sha = LevelShare.Publish(hostSide, big);
            Assert.True(client.Update(hostSide.Copy(), store.Get, out ack));
            Assert.Null(ack);
            Assert.Equal(sha, client.Waiting);
            Assert.Null(client.LevelFor("s1"));
            Assert.False(client.Update(hostSide.Copy(), store.Get, out ack));

            string gotSha;
            string gotJson;
            Assert.True(LevelPacket.Decode(LevelPacket.Encode(sha, big), out gotSha, out gotJson));
            store.Add(gotSha, gotJson);
            Assert.True(client.Update(hostSide.Copy(), store.Get, out ack));
            Assert.Equal(sha, ack);
            Assert.Null(client.Waiting);
            Assert.Equal(big, client.LevelFor("s1").Json);

            List<GateMember> members = new List<GateMember> { new GateMember { Name = "Client", OnSwofty = true, Ack = ack } };
            Assert.Equal(GateState.Ready, LevelGate.Check(members, sha).State);
        }

        [Fact]
        public void AClientRefusesALevelItCannotRead()
        {
            FakeLobby hostSide = new FakeLobby();
            LevelReceiver<Parsed> client = new LevelReceiver<Parsed>(json => { throw new FormatException("unknown kind \"oven\""); });
            string sha = LevelShare.Publish(hostSide, Level("a1b2c3d4e5f6", "s1", 10));
            string ack;

            Assert.True(client.Update(hostSide, null, out ack));

            string failure;
            Assert.True(LevelShare.IsAckFor(ack, sha, out failure));
            Assert.Equal("unknown kind \"oven\"", failure);
            Assert.Null(client.LevelFor("s1"));
            FakeLobby noBase = new FakeLobby();
            LevelShare.Publish(noBase, "{\"id\": \"a1b2c3d4e5f6\"}");
            Assert.True(new LevelReceiver<Parsed>(j => new Parsed()).Update(noBase, null, out ack));
            Assert.StartsWith("!", ack);
        }

        [Fact]
        public void FakeMembersParse()
        {
            List<FakeMember> fakes = FakeMembers.Parse(" Alex:swofty, Sam:none ,Kai:missing,Extra:on");

            Assert.Equal(new[] { "Alex", "Sam", "Kai" }, fakes.Select(f => f.Name));
            Assert.Equal(new[] { true, false, true }, fakes.Select(f => f.OnSwofty));
            Assert.Equal(new[] { false, false, true }, fakes.Select(f => f.NoAddons));
            Assert.Equal("Kim", FakeMembers.Parse("Kim").Single().Name);
            Assert.False(FakeMembers.Parse("Kim").Single().OnSwofty);
            Assert.Empty(FakeMembers.Parse(null));
        }

        [Fact]
        public void TheEnvelopeNeedsAnIdAndABaseScene()
        {
            LevelEnvelope env = LevelEnvelope.Parse(Level("a1b2c3d4e5f6", "s_dynamic_stage_01", 1));

            Assert.Equal("a1b2c3d4e5f6", env.Id);
            Assert.Equal("Pass the Plates", env.Name);
            Assert.Equal("s_dynamic_stage_01", env.Scene);
            Assert.Equal(3, env.Version);
            Assert.Throws<FormatException>(() => LevelEnvelope.Parse("[]"));
            Assert.Throws<FormatException>(() => LevelEnvelope.Parse("{\"base\": {\"scene\": \"s\"}}"));
            Assert.Throws<FormatException>(() => LevelEnvelope.Parse("{\"id\": \"x\"}"));
            Assert.Throws<FormatException>(() => LevelEnvelope.Parse("not json"));
        }

        [Fact]
        public void LobbyTellsAddonsOnlyAboutChanges()
        {
            int changes = 0;
            Lobby.Changed += () => changes++;
            List<LobbyMember> members = new List<LobbyMember>
            {
                new LobbyMember(1, "Me", true, true, "0.2.0"),
                new LobbyMember(2, "Sam", false, false, null),
            };

            Assert.True(Lobby.Set(true, true, members));
            Assert.False(Lobby.Set(true, true, new List<LobbyMember>(members)));
            members[1] = new LobbyMember(2, "Sam", false, false, "0.2.0");
            Assert.True(Lobby.Set(true, true, members));

            Assert.Equal(2, changes);
            Assert.True(Lobby.Online);
            Assert.True(Lobby.IsHost);
            Assert.True(Lobby.Members.All(m => m.OnSwofty));
            Assert.Throws<NotSupportedException>(() => Lobby.Members.Add(new LobbyMember(3, "X", false, false, null)));
            Assert.False(new LobbyMember(4, null, false, false, string.Empty).OnSwofty);
        }
    }
}
