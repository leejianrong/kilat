#!/bin/bash
# Apache-2.0
# Guest side of bench/capture.sh: one line per X toplevel window: ID X Y W H LEFT RIGHT TOP BOTTOM (the last four are the
# client-side shadow margins from _GTK_FRAME_EXTENTS, 0 if absent). Needs DISPLAY (Xorg session).
for id in $(xwininfo -root -children | grep -oE '^ +0x[0-9a-f]+ "' | tr -d ' "'); do
  g=$(xwininfo -id "$id" | awk '/Absolute upper-left X/{x=$4} /Absolute upper-left Y/{y=$4} /Width:/{w=$2} /Height:/{h=$2} END{print x,y,w,h}')
  e=$(xprop -id "$id" _GTK_FRAME_EXTENTS 2>/dev/null | sed -n 's/.*= //p' | tr -d ',')
  echo "$id $g ${e:-0 0 0 0}"
done
