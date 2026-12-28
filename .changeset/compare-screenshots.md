---
default: minor
---

Compare a frame with a screenshot of your running app, pixel by pixel. Select the frame, choose **Compare with screenshot** and enter the time the app was held at. Ink draws the frame at that exact moment, shows where the two differ and names the closest layer. It never resizes either picture, reads phone screenshots in Display P3 and keeps them on your computer. Use `.compare` in `ink-cli`, or let an agent call `compare_screenshot` on a folder you share with `--screenshots`.
