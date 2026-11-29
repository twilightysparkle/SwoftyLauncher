using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using Swofty.Overcooked2;
using Swofty.Overcooked2.Core;
using Xunit;

namespace Swofty.Overcooked2.Tests
{
    public class LevelAddonTests : HostTest
    {
        public LevelAddonTests()
        {
            Lobby.ResetForTests();
        }

        private static AddonRef Ref(string id, string version, string sha, string name = null)
        {
            return new AddonRef { Id = id, Version = version, Sha = sha, Name = name };
        }

        private static AddonPlayer Player(string name, bool onSwofty, params AddonRef[] addons)
        {
            return new AddonPlayer { Name = name, OnSwofty = onSwofty, Addons = addons.ToList() };
        }

        private static readonly List<AddonRef> Need = new List<AddonRef>
        {
            Ref("swofty.taco-stand", "1.0.0", "aaaaaaaaaaaaaaaa", "Taco Stand"),
            Ref("swofty.space-diner", "1.2.0", "bbbbbbbbbbbbbbbb", "Space Diner"),
        };

        [Fact]
        public void MemberDataCarriesTheCoreAndEveryLoadedAddon()
        {
            string value = Presence.Value("0.3.0", new[] { Ref("swofty.taco-stand", "1.0.0", "0123456789abcdef"), Ref("swofty.hello-kitchen", "0.1.0", null) });
            PresenceInfo info = Presence.Parse(value);

            Assert.Equal("{\"core\":\"0.3.0\",\"addons\":[{\"id\":\"swofty.taco-stand\",\"version\":\"1.0.0\",\"sha\":\"0123456789abcdef\"},"
                + "{\"id\":\"swofty.hello-kitchen\",\"version\":\"0.1.0\",\"sha\":\"\"}]}", value);
            Assert.Equal("0.3.0", info.Core);
            Assert.Equal(new[] { "swofty.taco-stand", "swofty.hello-kitchen" }, info.Addons.Select(a => a.Id));
            Assert.Equal("0123456789abcdef", info.Addons[0].Sha);
            Assert.Equal("1.0.0", info.Addons[0].Version);
        }

        [Fact]
        public void OlderAndBrokenMemberDataStillReadsAsSwofty()
        {
            PresenceInfo old = Presence.Parse("{\"core\":\"0.2.0\"}");
            PresenceInfo garbage = Presence.Parse("yes");
            PresenceInfo none = Presence.Parse(string.Empty);

            Assert.Equal("0.2.0", old.Core);
            Assert.Empty(old.Addons);
            Assert.Equal("unknown", garbage.Core);
            Assert.Empty(garbage.Addons);
            Assert.Null(none.Core);
            Assert.Null(Presence.Parse(null).Core);
            Assert.Single(Presence.Parse("{\"core\":\"0.3.0\",\"addons\":[{\"id\":\"a\"},{\"version\":\"1\"},7]}").Addons);
        }

        [Fact]
        public void TheAddonHashCoversEveryVisibleFile()
        {
            string a = Path.Combine(Root, "a");
            string b = Path.Combine(Root, "b");
            foreach (string dir in new[] { a, b })
            {
                Directory.CreateDirectory(Path.Combine(dir, "models"));
            }
            File.WriteAllText(Path.Combine(a, "swofty.json"), "{}");
            File.WriteAllText(Path.Combine(a, "models", "taco.obj"), "v 0 0 0");
            File.WriteAllText(Path.Combine(b, "models", "taco.obj"), "v 0 0 0");
            File.WriteAllText(Path.Combine(b, "swofty.json"), "{}");
            File.WriteAllText(Path.Combine(b, ".DS_Store"), "junk");

            string ha = AddonHash.Of(a);

            Assert.Equal(AddonHash.Length, ha.Length);
            Assert.Equal(ha, AddonHash.Of(b));
            File.WriteAllText(Path.Combine(b, "models", "taco.obj"), "v 0 0 1");
            Assert.NotEqual(ha, AddonHash.Of(b));
            Assert.Null(AddonHash.Of(Path.Combine(Root, "missing")));
        }

        [Fact]
        public void ALevelWithoutAddonsNeverBlocks()
        {
            AddonVerdict v = AddonCheck.Check(new List<AddonRef>(), new[] { Player("Sam", false) });

            Assert.True(v.Ok);
            Assert.Null(v.Reason);
        }

        [Fact]
        public void EveryoneWithTheHostsAddonsCanStart()
        {
            AddonVerdict v = AddonCheck.Check(Need, new[]
            {
                new AddonPlayer { Name = "Me", IsLocal = true, OnSwofty = true },
                Player("Kai", true, Need.ToArray()),
                Player("Alex", true, Need[1], Need[0], Ref("swofty.hello-kitchen", "0.1.0", "cccccccccccccccc")),
            });

            Assert.True(v.Ok);
        }

        [Fact]
        public void PlayersOffSwoftyAreAHardRefusal()
        {
            AddonVerdict one = AddonCheck.Check(Need, new[] { Player("Sam", false), Player("Kai", true) });
            AddonVerdict two = AddonCheck.Check(Need, new[] { Player("Sam", false), Player("Kim", false) });

            Assert.False(one.Ok);
            Assert.Equal("Sam isn't on Swofty Launcher, and this level needs addons", one.Reason);
            Assert.Equal("Sam isn't on Swofty Launcher, and this level needs addons.", one.Dialog);
            Assert.Equal("Sam and Kim aren't on Swofty Launcher, and this level needs addons", two.Reason);
        }

        [Fact]
        public void TheHostSeesWhatEachPlayerIsMissing()
        {
            AddonVerdict v = AddonCheck.Check(Need, new[]
            {
                Player("Kai", true),
                Player("Alex", true, Ref("swofty.taco-stand", "1.1.0", "dddddddddddddddd"), Need[1]),
                Player("Jo", true, Ref("swofty.taco-stand", "1.0.0", "eeeeeeeeeeeeeeee"), Need[1]),
                Player("Lee", true, Need.ToArray()),
            });

            Assert.False(v.Ok);
            Assert.Equal(new[] { "Kai", "Alex", "Jo" }, v.Missing.Select(m => m.Player));
            Assert.Equal("Kai: Taco Stand 1.0.0, Space Diner 1.2.0", v.Missing[0].Line);
            Assert.Equal("Alex: Taco Stand 1.0.0 (has 1.1.0)", v.Missing[1].Line);
            Assert.Equal("Jo: Taco Stand 1.0.0 (a different copy)", v.Missing[2].Line);
            Assert.StartsWith("Kai: Taco Stand 1.0.0, Space Diner 1.2.0\nAlex: ", v.Dialog);
            Assert.EndsWith("They can get them from Discover in Swofty Launcher, or from the level's description.", v.Dialog);
            Assert.StartsWith("Missing addons: Kai: Taco Stand 1.0.0, Space Diner 1.2.0; Alex:", v.Reason);
        }

        [Fact]
        public void OffSwoftyWinsOverMissingAddons()
        {
            AddonVerdict v = AddonCheck.Check(Need, new[] { Player("Kai", true), Player("Sam", false) });

            Assert.Equal("Sam isn't on Swofty Launcher, and this level needs addons", v.Reason);
            Assert.Single(v.Missing);
        }

        [Fact]
        public void TheRequirementIsTheHostsLoadedCopy()
        {
            List<AddonRef> level = new List<AddonRef> { Ref("swofty.taco-stand", "1.0.0", null, "Taco Stand"), Ref("swofty.space-diner", "1.0.0", null) };
            List<AddonRef> hostLoaded = new List<AddonRef> { Ref("swofty.taco-stand", "1.0.3", "aaaaaaaaaaaaaaaa", "Taco Stand") };

            List<AddonRef> need = AddonCheck.Required(level, hostLoaded);

            Assert.Equal("1.0.3", need[0].Version);
            Assert.Equal("aaaaaaaaaaaaaaaa", need[0].Sha);
            Assert.Equal("1.0.0", need[1].Version);
            Assert.Null(need[1].Sha);
            Assert.Empty(AddonCheck.Missing(need, new[] { Ref("swofty.taco-stand", "1.0.3", "aaaaaaaaaaaaaaaa"), Ref("swofty.space-diner", "1.0.0", "ffffffffffffffff") }));
        }

        [Fact]
        public void AMissingGuestAsksItsLauncherForTheHostsVersions()
        {
            List<AddonGap> gaps = AddonCheck.Missing(Need, new[] { Need[1] });
            Dictionary<string, object> evt = (Dictionary<string, object>)Json.Parse(AddonCheck.NeedAddons("a1b2c3d4e5f6", gaps));
            List<object> addons = (List<object>)evt["addons"];
            Dictionary<string, object> first = (Dictionary<string, object>)addons[0];

            Assert.Equal("need_addons", evt["event"]);
            Assert.Equal("lobby", evt["for"]);
            Assert.Equal("a1b2c3d4e5f6", evt["level"]);
            Assert.Single(addons);
            Assert.Equal("swofty.taco-stand", first["id"]);
            Assert.Equal("1.0.0", first["version"]);
            string dialog = AddonCheck.GuestDialog("Swooftyy", "Taco Tuesday", gaps);
            Assert.StartsWith("Swooftyy wants to play Taco Tuesday. You need:\nTaco Stand 1.0.0\n", dialog);
            Assert.EndsWith("Get them from Discover in Swofty Launcher, or from the level's description.", dialog);
        }

        [Fact]
        public void AGuestAcksWhatItCanPlay()
        {
            List<AddonGap> none = new List<AddonGap>();
            List<AddonGap> gaps = AddonCheck.Missing(Need, new[] { Need[1] });

            Assert.Null(AddonCheck.GuestAck("abc", null, false, null, none));
            Assert.Equal(string.Empty, AddonCheck.GuestAck(null, null, false, null, none));
            Assert.Equal("abc", AddonCheck.GuestAck(null, "abc", true, null, none));
            Assert.Equal("!abc missing Taco Stand 1.0.0", AddonCheck.GuestAck(null, "abc", true, null, gaps));
            Assert.Equal("!abc missing Taco Stand 1.0.0", AddonCheck.GuestAck(null, "abc", false, "unknown kind", gaps));
            Assert.Equal("!abc unknown kind", AddonCheck.GuestAck(null, "abc", false, "unknown kind", none));
        }

        [Fact]
        public void TheBlockedKeyNamesTheAttemptAndTheLevel()
        {
            string value = AddonCheck.BlockedValue(3, "a1b2c3d4e5f6");

            Assert.Equal("3 a1b2c3d4e5f6", value);
            Assert.Equal("a1b2c3d4e5f6", AddonCheck.BlockedLevel(value));
            Assert.Null(AddonCheck.BlockedLevel(string.Empty));
            Assert.Null(AddonCheck.BlockedLevel("3"));
        }

        [Fact]
        public void TheEnvelopeReadsTheLevelsAddons()
        {
            LevelEnvelope env = LevelEnvelope.Parse("{\"schema\": 2, \"id\": \"a1b2c3d4e5f6\", \"base\": {\"scene\": \"s1\"}, \"addons\": [{\"id\": \"swofty.taco-stand\", \"version\": \"1.0.0\", \"name\": \"Taco Stand\"}]}");
            LevelEnvelope v1 = LevelEnvelope.Parse("{\"id\": \"a1b2c3d4e5f6\", \"base\": {\"scene\": \"s1\"}}");

            Assert.Equal("Taco Stand 1.0.0", env.Addons.Single().Label);
            Assert.Empty(v1.Addons);
        }

        [Fact]
        public void AGuestKeepsTheEnvelopeOfALevelItCannotBuildYet()
        {
            FakeLevelLobby lobby = new FakeLevelLobby();
            LevelShare.Publish(lobby, "{\"id\": \"a1b2c3d4e5f6\", \"name\": \"Taco Tuesday\", \"base\": {\"scene\": \"s1\"}, \"addons\": [{\"id\": \"swofty.taco-stand\", \"version\": \"1.0.0\"}]}");
            LevelReceiver<object> client = new LevelReceiver<object>(json => { throw new FormatException("unknown kind swofty.taco-stand/comal"); });
            string ack;

            Assert.True(client.Update(lobby, null, out ack));
            Assert.Null(client.Level);
            Assert.Equal("Taco Tuesday", client.Envelope.Name);
            Assert.Single(client.Envelope.Addons);
            Assert.StartsWith("!", ack);
        }

        [Fact]
        public void LobbyPacketsRoundTripAndRejectStrangers()
        {
            LobbyPacket p = new LobbyPacket { Kind = "swofty.taco-stand/emote", From = 76561198000000001UL, Data = "{\"emote\":\"dance\"}\nsecond line" };

            LobbyPacket back = LobbyPacket.Decode(p.Encode());

            Assert.Equal(p.Kind, back.Kind);
            Assert.Equal(p.From, back.From);
            Assert.Equal(p.Data, back.Data);
            Assert.Null(LobbyPacket.Decode(Encoding.UTF8.GetBytes("SWOFTYEV2\nk\n1\nd")));
            Assert.Null(LobbyPacket.Decode(Encoding.UTF8.GetBytes("SWOFTYEV1\nk\nnot-a-number\nd")));
            Assert.Null(LobbyPacket.Decode(new byte[] { 0xff, 0xfe }));
            Assert.Throws<ArgumentException>(() => new LobbyPacket { Kind = "a\nb", Data = "x" }.Encode());
            Assert.Throws<ArgumentException>(() => new LobbyPacket { Kind = "k", Data = new string('x', 5000) }.Encode());
        }

        [Fact]
        public void LobbySendGoesThroughTheCoreOnlyWhenOnline()
        {
            List<string> sent = new List<string>();

            Assert.False(Lobby.Send("my.addon/ping", "1"));
            Lobby.SendBackend = (kind, data) => { sent.Add(kind + "=" + data); return true; };
            Assert.True(Lobby.Send("my.addon/ping", null));
            Assert.Throws<ArgumentException>(() => Lobby.Send("two\nlines", "x"));
            Assert.Equal(new[] { "my.addon/ping=" }, sent);

            LobbyMessage got = null;
            Lobby.Received += m => got = m;
            Lobby.RaiseReceived(new LobbyMessage("my.addon/ping", "2", 7UL, "Kai"));
            Assert.Equal("Kai", got.FromName);
            Assert.Equal("2", got.Data);
        }

        private sealed class FakeLevelLobby : ILobbyData
        {
            private readonly Dictionary<string, string> values = new Dictionary<string, string>();

            public string Get(string key)
            {
                string v;
                return values.TryGetValue(key, out v) ? v : string.Empty;
            }

            public bool Set(string key, string value)
            {
                values[key] = value;
                return true;
            }
        }
    }
}
