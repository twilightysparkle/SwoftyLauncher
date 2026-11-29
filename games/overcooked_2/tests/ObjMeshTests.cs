using System;
using Swofty.Overcooked2.Core;
using Xunit;

namespace Swofty.Overcooked2.Tests
{
    public class ObjMeshTests
    {
        private const string Quad = @"# a quad
v 0 0 0
v 1 0 0
v 1 0 1
v 0 0 1
vt 0 0
vt 1 0
vt 1 1
vt 0 1
vn 0 1 0
f 1/1/1 2/2/1 3/3/1 4/4/1
";

        [Fact]
        public void FansAQuadIntoTwoTriangles()
        {
            ObjMesh m = ObjMesh.Parse(Quad);

            Assert.Equal(4, m.VertexCount);
            Assert.Equal(new[] { 0, 1, 2, 0, 2, 3 }, m.Triangles);
            Assert.Equal(new[] { 1f, 1f }, new[] { m.Uvs[4], m.Uvs[5] });
            Assert.True(m.HasNormals);
            Assert.Equal(new[] { 0f, 0f, 0f, 1f, 0f, 1f }, m.Bounds());
        }

        [Fact]
        public void SharesCornersAndReadsNegativeIndices()
        {
            ObjMesh m = ObjMesh.Parse("v 0 0 0\nv 1 0 0\nv 0 1 0\nv 1 1 0\nf -4 -3 -2\nf -3 -1 -2\n");

            Assert.Equal(4, m.VertexCount);
            Assert.Equal(new[] { 0, 1, 2, 1, 3, 2 }, m.Triangles);
            Assert.False(m.HasNormals);
        }

        [Fact]
        public void KeepsCornersWithDifferentUvsApart()
        {
            ObjMesh m = ObjMesh.Parse("v 0 0 0\nv 1 0 0\nv 0 1 0\nvt 0 0\nvt 1 1\nf 1/1 2/1 3/1\nf 1/2 3/2 2/2\n");

            Assert.Equal(6, m.VertexCount);
        }

        [Theory]
        [InlineData("v 0 0\n", "line 1: \"v\" needs 3 numbers")]
        [InlineData("v 0 0 x\n", "line 1: \"x\" is not a number")]
        [InlineData("v 0 0 0\nf 1 2 3\n", "line 2: vertex 2 does not exist")]
        [InlineData("v 0 0 0\nf 1 1\n", "line 2: a face needs at least 3 corners")]
        [InlineData("v 0 0 0\n", "the model has no faces")]
        [InlineData("v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1/9 2 3\n", "line 4: uv or normal 9 does not exist")]
        public void RefusesBrokenModels(string obj, string error)
        {
            FormatException e = Assert.Throws<FormatException>(() => ObjMesh.Parse(obj));
            Assert.Equal(error, e.Message);
        }
    }
}
