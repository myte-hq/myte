Use Ctrl + U and Ctrl + D to scroll this help window. The bottom line of the screen always shows the keys for the current view.

Before you play, open the provider settings with Ctrl + O. Pick a provider, sign in or give an API key, and choose the models.

Myte starts in the session picker. Type a name to open or create a named session, or press Enter to continue the active session. Myte saves all sessions automatically.

Each session is a tree of checkpoints. A checkpoint is in edit mode or in play mode. When a checkpoint closes, it gets a stamp: a label for what happened in it. Then a child checkpoint starts from its context. The agent can close a checkpoint, or you can press "c" in the hub.

A closed checkpoint takes no more rounds. To try another path, go to an earlier checkpoint and create a branch from it.

The session hub shows the checkpoint tree and the agents of the active checkpoint. Press Enter on the active checkpoint to open the Chat, where you talk to the master agent. Press Enter on an agent to read the chat of that agent.

In the Chat, the agent can ask for a message, a choice from a list, or a confirmation. Use Ctrl + Z and Ctrl + Y to undo and redo the last step of the chat.

The other views help you follow the agents and debug them. The timeline shows each event of the active checkpoint, one column per agent. Ctrl + F searches a chat and the context that the agent gets. Ctrl + L shows the log console.
