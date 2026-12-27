# Connect an Allen & Heath CQ mixer

The mixer takes one control connection. While SoftPresenter has it, no other program can, so first switch off the mixer's connection in any other program that uses it.

1. Open **Settings › Integrations › Allen & Heath CQ**.
2. Type the mixer's IP address and press **Connect**.
3. The channels show under **Channels**, with their mutes and levels.

SoftPresenter only reads the mixer until you allow more under **What SoftPresenter may do**. It never sets a level above **Level ceiling, in dB**.

**Let Go** gives the connection back, so another program can take it.

## Microphones that follow the camera

1. [Connect the ATEM](atem.md) too.
2. Under **What SoftPresenter may do**, switch on **Mutes**.
3. Under **Mics follow the camera**, each camera has a row. In **Opens**, type the channels to open when it goes on program, and in **Closes** the ones to mute. Put commas between them: `1, 2`.
4. Switch on **Mixer automations**. Nothing changes until the next cut.

A microphone that somebody has just muted or opened at the mixer is left alone. To stop the automation at any time, switch **Mixer automations** off.

Try it before a service, with somebody at the mixer.
