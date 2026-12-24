---
title: xanadu
weight: 7
aliases:
  - /docs/capriccio/
---

# xanadu

In which I build buildings arranged in ways that could not exist in the real world.

{{< play name="xanadu" src="/media/xanadu.mp4" poster="/media/xanadu.png"
    alt="Walking down the hall of the arcade, lit signs over the cabinets on both sides and the nook's doorway at the far end" >}}

You start in a field outside a village, at a stone that says what there is to
find. The arcade is one of the buildings. Its hall has a cabinet for every game,
and every one of them is a real game with a repo of its own, built on this
engine.

Past the last cabinet the building stops behaving. There is a nook, a cellar
with a pool table, a pool, a hot tub, a sauna, a zen garden, a koi pond, a
gallery whose painting has no bottom, a hall of mirrors, a white room with a
mirrored sphere, a tesseract on a plinth, and a sun behind a door you cannot
see.

A rainbow bridge rises out of the village and it is not finished. Work out what
a room is for and you earn another piece of it. The crane at the head of the
work is where you lay that piece, and the head carries you out along the arc as
it goes. Walk it to the end and see what is over there.

The ground is the surface of a globe, so walking far enough in one direction
brings you back to the building from the other side.

One of the places it goes is up. `./orbit` puts you on the moon's own ring and
carries you round, and you look where you like while it does.

{{< play name="orbit" build="xanadu" with="--orbit" src="/media/orbit.mp4" poster="/media/orbit.png"
    alt="A blue and green planet seen from orbit, its air a bright rim against the black, bands of white cloud over its land and stars behind it" >}}

![Fourteen frames in a grid: a hall of arcade cabinets under lit signs, a reading nook with a red rug, a cellar with a pool table and a fire, a lit pool in a tiled room, a walled garden, a koi pond under autumn trees, a gallery with a Mandelbrot painting on the wall, a dim back room with a figure in it, a hall of mirrors, a white room with a mirrored sphere, a rainbow bridge rising out of a village at sunset, the top of that same bridge with a gate and a golden tree at the end of it, a long hall with a fire burning at the end, and a blue and red room with a tesseract on a plinth](/media/rooms.png)

## Walking in

In this tab, with nothing to install, at [xanadu.jva.lol](https://xanadu.jva.lol).
It wants a keyboard, a mouse and a browser with WebGPU.

On your own machine, which also builds the games the cabinets run:

```
git clone https://github.com/jvalol/blitzkit-project.git
cd blitzkit-project && ./play
```

**W A S D** to walk, the mouse to look, and click once to let it take the mouse.
**Return** uses whatever you are looking at. **H** lists the keys. Hold
**Escape** to leave.

[github.com/jvalol/xanadu](https://github.com/jvalol/xanadu)
