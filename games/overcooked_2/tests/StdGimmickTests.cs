using System;
using System.Collections.Generic;
using Swofty.Overcooked2.Content;
using Swofty.Overcooked2.Core;
using UnityEngine;
using Xunit;

namespace Swofty.Overcooked2.Tests
{
    public sealed class StdGimmickTests : IDisposable
    {
        private const string Kind = "swofty.dungeon-works/rat";

        private readonly List<string> sent = new List<string>();

        public StdGimmickTests()
        {
            Lobby.ResetForTests();
            Lobby.SendBackend = (kind, data) =>
            {
                sent.Add(kind + "|" + data);
                return true;
            };
        }

        public void Dispose()
        {
            Lobby.ResetForTests();
        }

        private static List<LobbyMember> Members(bool hostIsLocal)
        {
            return new List<LobbyMember>
            {
                new LobbyMember(1, "Host", hostIsLocal, true, "0.4.0"),
                new LobbyMember(2, "Guest", !hostIsLocal, false, "0.4.0"),
            };
        }

        [Fact]
        public void OfflineThisMachineDecidesAndTheFirstDecisionStands()
        {
            using (Decisions d = new Decisions(Kind))
            {
                List<string> seen = new List<string>();
                d.Decided += (k, v) => seen.Add(k + "=" + v);

                Assert.True(d.IsHost);
                Assert.True(d.Decide("rat0/trip0", "shoo:18.80"));
                Assert.False(d.Decide("rat0/trip0", "steal:22.49:plate"));

                string value;
                Assert.True(d.TryGet("rat0/trip0", out value));
                Assert.Equal("shoo:18.80", value);
                Assert.Equal(new[] { "rat0/trip0=shoo:18.80" }, seen);
            }
        }

        [Fact]
        public void TheHostSendsEachDecisionAndSendsThemAllAgainEverySecond()
        {
            Lobby.Set(true, true, Members(true));
            using (Decisions d = new Decisions(Kind))
            {
                d.Decide("rat0/trip0", "steal:22.49:plate");
                d.Decide("rat0/trip1", "shoo:44.07");

                Assert.Equal(new[]
                {
                    Kind + "|d\t" + d.Epoch + "\trat0/trip0\tsteal:22.49:plate",
                    Kind + "|d\t" + d.Epoch + "\trat0/trip1\tshoo:44.07",
                }, sent);

                d.Tick(0.6f);
                Assert.Equal(2, sent.Count);
                d.Tick(0.6f);
                Assert.Equal(Kind + "|d\t" + d.Epoch + "\trat0/trip0\tsteal:22.49:plate\nd\t" + d.Epoch + "\trat0/trip1\tshoo:44.07", sent[2]);
            }
        }

        [Fact]
        public void TheHostHearsAGuestAskAndIgnoresAGuestsDecisions()
        {
            Lobby.Set(true, true, Members(true));
            using (Decisions d = new Decisions(Kind))
            {
                List<string> asked = new List<string>();
                d.Asked += (k, v, from) => asked.Add(k + "=" + v + " from " + from);

                d.Ask("rat0/trip0", "shoo:19.10");
                Lobby.RaiseReceived(new LobbyMessage(Kind, "a\trat0/trip0\tshoo:19.20", 2, "Guest"));
                Lobby.RaiseReceived(new LobbyMessage(Kind, "d\tforged\trat0/trip0\tsteal:20.00:plate", 2, "Guest"));
                Lobby.RaiseReceived(new LobbyMessage("other.addon/rat", "a\trat0/trip0\tshoo:19.30", 2, "Guest"));

                Assert.Equal(new[] { "rat0/trip0=shoo:19.10 from 0", "rat0/trip0=shoo:19.20 from 2" }, asked);
                Assert.Equal(0, d.Count);
                Assert.Empty(sent);
            }
        }

        [Fact]
        public void AGuestAsksTheHostAndTakesOnlyTheHostsWord()
        {
            Lobby.Set(true, false, Members(false));
            using (Decisions d = new Decisions(Kind))
            {
                List<string> seen = new List<string>();
                d.Decided += (k, v) => seen.Add(k + "=" + v);

                Assert.False(d.IsHost);
                Assert.False(d.Decide("rat0/trip0", "shoo:18.80"));
                d.Ask("rat0/trip0", "shoo:18.80");
                Assert.Equal(new[] { Kind + "|a\trat0/trip0\tshoo:18.80" }, sent);

                Lobby.RaiseReceived(new LobbyMessage(Kind, "d\te1\trat0/trip0\tsteal:22.49:plate", 2, "Guest"));
                Assert.Empty(seen);

                string fromHost = "d\te1\trat0/trip0\tsteal:22.49:plate\nd\te1\trat0/trip1\tshoo:44.07";
                Lobby.RaiseReceived(new LobbyMessage(Kind, fromHost, 1, "Host"));
                Lobby.RaiseReceived(new LobbyMessage(Kind, fromHost, 1, "Host"));
                Assert.Equal(new[] { "rat0/trip0=steal:22.49:plate", "rat0/trip1=shoo:44.07" }, seen);

                Lobby.RaiseReceived(new LobbyMessage(Kind, "d\te2\trat0/trip0\tshoo:18.90", 1, "Host"));
                string value;
                Assert.True(d.TryGet("rat0/trip0", out value));
                Assert.Equal("shoo:18.90", value);
                Assert.Equal(1, d.Count);
                Assert.False(d.TryGet("rat0/trip1", out value));
            }
        }

        [Fact]
        public void ADecisionIsOneLine()
        {
            using (Decisions d = new Decisions(Kind))
            {
                Assert.Throws<ArgumentException>(() => d.Decide("", "x"));
                Assert.Throws<ArgumentException>(() => d.Decide("a\tb", "x"));
                Assert.Throws<ArgumentException>(() => d.Decide("a", "x\ny"));
                Assert.Throws<ArgumentException>(() => d.Ask("a", null));
            }
            Assert.Throws<ArgumentException>(() => new Decisions("two\nlines"));
        }

        [Fact]
        public void AShoveGoesToTheFreeSideOrAwayFromTheMiddle()
        {
            Assert.Equal(1, Kitchen.PushSide(-0.3f, true, false));
            Assert.Equal(-1, Kitchen.PushSide(0.3f, false, true));
            Assert.Equal(1, Kitchen.PushSide(0.2f, true, true));
            Assert.Equal(-1, Kitchen.PushSide(-0.2f, true, true));
            Assert.Equal(1, Kitchen.PushSide(0f, false, false));
        }

        [Fact]
        public void NearestFindsTheClosestFreeCellWithinTheRadius()
        {
            HashSet<Cell> free = new HashSet<Cell> { new Cell(3, 0), new Cell(0, -2), new Cell(5, 5) };

            Assert.Equal(new Cell(0, -2), Kitchen.Nearest(new Cell(0, 0), free.Contains, 6));
            Assert.Equal(new Cell(3, 0), Kitchen.Nearest(new Cell(2, 0), free.Contains, 6));
            Assert.Null(Kitchen.Nearest(new Cell(-5, -5), free.Contains, 3));
            Assert.Null(Kitchen.Nearest(new Cell(5, 5), c => false, 6));
        }

        private static Vector3 V(float x, float y, float z)
        {
            return new Vector3 { x = x, y = y, z = z };
        }

        [Fact]
        public void ARouteMeasuresItsLegsAlongTheFloorAndKnowsItsHops()
        {
            Route r = new Route(V(0f, 0f, 0f)).To(V(3f, 0.5f, 0f)).Hop(V(3f, 0f, 4f), 1f);

            Assert.Equal(3, r.Count);
            Assert.Equal(3f, r.DistanceTo(1), 4);
            Assert.Equal(7f, r.Length, 4);
            Assert.False(r.Hopping(1f));
            Assert.True(r.Hopping(5f));
            Assert.Equal(4f, r[2].z);

            Route back = r.Reversed();
            Assert.Equal(7f, back.Length, 4);
            Assert.Equal(4f, back[0].z);
            Assert.Equal(0f, back[2].x);
            Assert.True(back.Hopping(2f));
            Assert.False(back.Hopping(5f));

            Route twice = Route.Through(V(0f, 0f, 0f), V(0f, 0f, 2f)).Then(Route.Through(V(0f, 0f, 2f), V(1f, 0f, 2f)));
            Assert.Equal(3f, twice.Length, 4);
            Assert.Throws<ArgumentException>(() => r.Hop(V(0f, 0f, 0f), -1f));
            Assert.Throws<ArgumentException>(() => Route.Through());
        }

        [Fact]
        public void AClipBlendsItsKeysAndSwingsAndLoops()
        {
            RigClip c = new RigClip("run", 1f, true)
                .Key("body", 0f, AnimationChannel.OffsetY, 0f)
                .Key("body", 0.5f, AnimationChannel.OffsetY, 0.2f)
                .Swing("tail", AnimationChannel.Yaw, 30f, 0.25f);

            Assert.Equal(0f, c.Value("body", AnimationChannel.OffsetY, 0f), 4);
            Assert.Equal(0.2f, c.Value("body", AnimationChannel.OffsetY, 0.5f), 4);
            Assert.Equal(c.Value("body", AnimationChannel.OffsetY, 0.25f), c.Value("body", AnimationChannel.OffsetY, 1.25f), 4);
            Assert.Equal(30f, c.Value("tail", AnimationChannel.Yaw, 0f), 3);
            Assert.Equal(1f, c.Value("ears", AnimationChannel.Scale, 0.3f));
            Assert.Equal(0f, c.Value("ears", AnimationChannel.Pitch, 0.3f));
            Assert.Throws<ArgumentException>(() => c.Key("body", 1.5f, AnimationChannel.OffsetY, 0f));
            Assert.Throws<ArgumentException>(() => new RigClip("short", 0.01f, false));
        }

        [Fact]
        public void APoolIsFullInsideAndFadesToItsEdge()
        {
            Assert.Equal(1f, Gloom.Pool(0f, 2f));
            Assert.Equal(1f, Gloom.Pool(0.7f, 2f));
            Assert.Equal(0.5f, Gloom.Pool(1.35f, 2f), 3);
            Assert.Equal(0f, Gloom.Pool(2f, 2f));
            Assert.Equal(0f, Gloom.Pool(1f, 0f));
        }

        [Fact]
        public void TheRoomFadesToTheOutsideOverItsEdge()
        {
            Func<float, float, float> inside = (x, z) => Gloom.Inside(x, z, -7f, -5f, 7f, 5f, 1f);

            Assert.Equal(1f, inside(0f, 0f));
            Assert.Equal(1f, inside(7f, 5f));
            Assert.Equal(0.5f, inside(-7.5f, 0f), 4);
            Assert.Equal(0.5f, inside(7.3f, 5.4f), 4);
            Assert.Equal(0f, inside(0f, 9f));

            Assert.Equal(0.4f, Gloom.Darkness(0.4f, 0.9f, 1f, 0f), 4);
            Assert.Equal(0.9f, Gloom.Darkness(0.4f, 0.9f, 0f, 0f), 4);
            Assert.Equal(0.2f, Gloom.Darkness(0.4f, 0.9f, 1f, 0.5f), 4);
            Assert.Equal(0f, Gloom.Darkness(0.4f, 0.9f, 1f, 1.5f), 4);
        }

        [Fact]
        public void HidingAMergedPieceCollapsesOnlyItsTriangles()
        {
            int[] tris = { 0, 1, 2, 3, 4, 5, 6, 7, 8 };

            Assert.True(MergedMesh.Collapse(tris, 3, 3));
            Assert.Equal(new[] { 0, 1, 2, 3, 3, 3, 6, 7, 8 }, tris);
            Assert.True(MergedMesh.Collapse(tris, 9, 0));
            Assert.False(MergedMesh.Collapse(tris, 6, 6));
            Assert.False(MergedMesh.Collapse(tris, 0, 4));
            Assert.False(MergedMesh.Collapse(null, 0, 3));

            Assert.True(MergedMesh.Owns("Wizard_Book_01", "Wizard_Book_01"));
            Assert.True(MergedMesh.Owns("Wizard_Book_01 (UnityEngine.GameObject) [12]", "Wizard_Book_01"));
            Assert.False(MergedMesh.Owns("Wizard_Book_011", "Wizard_Book_01"));
            Assert.False(MergedMesh.Owns(null, "Wizard_Book_01"));
        }

        [Fact]
        public void SceneryIsEmptyOutsideAKitchenAndChecksItsArguments()
        {
            Assert.Empty(Scenery.Find("candelabra"));
            Assert.Empty(Scenery.Materials);
            Assert.Equal(0, Scenery.Hide("candelabra"));
            Assert.Equal(0, Scenery.HideMaterial("mat_wizard_book_01"));

            Assert.Throws<ArgumentException>(() => Scenery.Find(""));
            Assert.Throws<ArgumentException>(() => Scenery.Hide(""));
            Assert.Throws<ArgumentException>(() => Scenery.HideMaterial(null));
            Assert.Throws<ArgumentException>(() => Scenery.Restyle("", null, 1f, default(Color)));
        }
    }
}
