#!/usr/bin/env python3
"""Writes the SQLite images database_test.cpp compares into the folder given as the first argument."""
import sqlite3
import sys
from pathlib import Path

ROWS = 900


def career(path, page=4096, churn=False, vacuum=False, change=None):
    db = sqlite3.connect(path)
    db.execute(f"PRAGMA page_size = {page}")
    db.execute("CREATE TABLE Player (TeamID INTEGER, Name TEXT, Money REAL)")
    db.execute("CREATE TABLE Staff (StaffID INTEGER PRIMARY KEY, Name TEXT, Notes BLOB)")
    db.execute("CREATE TABLE Pair (A INTEGER, B TEXT, C INTEGER, PRIMARY KEY (A, B)) WITHOUT ROWID")
    db.execute("CREATE INDEX StaffName ON Staff (Name)")
    db.execute("CREATE VIEW Names AS SELECT Name FROM Staff")
    if churn:
        db.execute("CREATE TABLE Gone (x)")
        db.executemany("INSERT INTO Gone VALUES (?)", [("x" * 300,)] * 400)
    db.execute("INSERT INTO Player VALUES (2, 'Ada', 1.5)")
    order = range(ROWS, 0, -1) if churn else range(1, ROWS + 1)
    db.executemany("INSERT INTO Staff VALUES (?, ?, ?)", [(i, f"Name {i}", bytes([i % 251]) * (i * 23 % 9000)) for i in order])
    db.executemany("INSERT INTO Pair VALUES (?, ?, ?)", [(i % 7, f"key {i} " + "k" * (i % 900), i) for i in order])
    if churn:
        db.execute("DROP TABLE Gone")
    if change:
        db.execute(change)
    db.commit()
    if vacuum:
        db.execute("VACUUM")
    db.close()


def main():
    out = Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    for old in out.glob("*.db"):
        old.unlink()
    career(out / "base.db")
    career(out / "layout.db", churn=True)
    career(out / "pages.db", page=1024, vacuum=True)
    career(out / "large.db", page=65536)
    career(out / "row.db", change="UPDATE Player SET TeamID = 3")
    career(out / "long.db", change="UPDATE Staff SET Notes = zeroblob(length(Notes)) WHERE StaffID = 391")
    career(out / "pair.db", change="DELETE FROM Pair WHERE C = 450")
    career(out / "table.db", change="CREATE TABLE Extra (x)")
    career(out / "column.db", change="ALTER TABLE Player ADD COLUMN Age INTEGER")


main()
