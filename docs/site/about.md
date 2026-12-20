---
title: About
description: What Tokigami is, why it exists, what the name means and who makes it.
order: 10
---

# About Tokigami

Tokigami is a video editor for Omarchy. Local, fast, and yours.

It opens at once, plays every frame, does everything from the keyboard and follows your Omarchy
theme live. Your films stay on your own drives. There is no account, no cloud and nothing to
unlock. If you have a coding agent, it can work in the open film through the editor's own
commands, one undo step per change. If you don't, the editor is complete without it.

It is an alpha. It saves your work all the time and comes back after a crash, but there are rough
edges, and we want to hear about the ones you find ([feedback](/feedback)).

## Why it exists

Jesper cut his films in Premiere Pro on Windows. When he moved to Omarchy, Premiere couldn't come
with him, and he was left without an editor to sit down in. He tried Kdenlive and didn't like it,
and it ran very slowly for him, because it does its work without the graphics card. He tried
FilmCraft, and it wasn't good enough yet: it was trying to be Premiere and wasn't close. So he
forked it and started working on it. That fork is Tokigami.

He already had two tools of his own running in the background, roughcut and vocut. One lays
footage against the voice-over, the other cuts the voice-over takes. He built them into Tokigami
so other people can work like that too ([rough cut](/rough-cut), [VO cut](/vo-cut)).

## A human editor that takes help

You can find videos made completely by AI, and a talking-head channel can probably run a fully
automatic edit. If you build things, or make nature films, you can't have a workflow that is
all machine, and Jesper wouldn't want one. He wants to edit his own films. He doesn't want a
machine to edit them for him, he wants it to help, the way a car gets him somewhere faster. What
he wants is a timeline that isn't blank when he sits down, and after that every creative choice
is his: the music, the adjustments, the timing.

So Tokigami is a human editor, built to get help from an agent. The agent does the slow first
pass and the jobs nobody wants to do by hand, and you tell the story.

He finds it a much better editor than Premiere Pro now, and certainly better than FilmCraft. It
hasn't crashed on him yet, and right now he is cutting a very long film with a lot of clips in it.
Whether that's Tokigami or Omarchy, nobody knows.

On the way it made editing fun again. That is the whole point of the project: less fighting the
tool, more telling the story. The rest of what it believes is on the [philosophy](/philosophy)
page.

## The name

時紙, *toki* (time) and *kami* (paper). It is built like origami, 折り紙, folded paper. So Tokigami
is time paper: the paper you fold time on.

A film is one long sheet of time. Editing folds it so the parts that matter touch. Nothing is
thrown away, nothing is glued, and every fold can be opened again. That is what undo is for.

It does not literally say "fold time" in Japanese (that would be 時を折る, *toki o oru*). We like it
more for that.

The mark is a red pixel seal with 時 on it.

## Who makes it

[Jesper Makes](https://jespermakes.com) started Tokigami. Jesper is a Danish woodworker and
YouTuber. He started woodworking and YouTube in 2020 with no background in either, and he has told
stories on YouTube ever since. He cuts his own films in Tokigami, on Omarchy, every week. It is his
only editor, which is a good reason for it never to lose work.

He doesn't make it alone. Who makes it with him is on the [people](/people) page. It is open
source, so the next person can fix what bugs them. See [contribute](/contribute).

## Built on FilmCraft

Tokigami is built on [FilmCraft](https://github.com/storytold/filmcraft) by the ArtCraft team, an
open source video editor written in Rust, licensed MIT or Apache-2.0. Almost all of the engine is
theirs: decoding, the timeline, colour, sound and export. Tokigami adds the look, the Start page,
Record, the agent panel and a lot of small things for the way films get cut here.

Tokigami keeps the same licence, MIT or Apache-2.0, your choice. If you like the engine, go and
give them a star.
