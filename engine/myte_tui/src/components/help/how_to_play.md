Before you play, open the provider settings with Ctrl + V. Pick a provider, sign in or give an API key, and choose the models.

Myte opens the last session in the Hub. Press Ctrl + O, or open the menu with Esc and choose Open. Type a name to open a session or to create a new one. Myte saves all sessions automatically. A new session gets its file after the first round. Press Ctrl + S to save the session under another name.

Each session is a tree of checkpoints. A checkpoint is in edit mode or in play mode. When a checkpoint closes, it gets a stamp: a label for what happened in it. Then a child checkpoint starts from its context. The agent can close a checkpoint, or you can press "c" in the Hub to create a branch. First pick the game mode of the branch, then write the stamp of the current checkpoint. The branch asks the agent to read up on the lore. Before the kickoff starts, you can write your own message instead.

A closed checkpoint takes no more rounds. To try another path, view an earlier checkpoint and press "c" to create a branch from it.

Press Del in the Hub to delete the viewed checkpoint. Only a checkpoint with no branches can go. Undo cannot bring it back, so Myte asks first. When its parent has no branches left, the parent opens again: press Ctrl + Z in its chat to undo the lock, then the round before it. A delete of the root checkpoint deletes the whole session. The session file moves to the trash dir.

The Hub shows one checkpoint, with a card for its parent, for itself and for each child. Press Left to view the parent, and Right or a number to view a child. The card of the active checkpoint has a green title: the agents work there. Press Enter to open the Chat, where you talk to the master agent. Press "a" or Ctrl + A to see the agents of the checkpoint and read their chats.

In the Chat, the agent can ask for a message, a choice from a list, or a confirmation. Use Ctrl + Z and Ctrl + Y to undo and redo the last step of the chat. Each chat keeps its own draft.

You can view any checkpoint. When you send a message, undo, redo or create a child there, that checkpoint becomes the active one. While a round runs, the active checkpoint cannot change.

Each view stays on the checkpoint or the lore entry that it shows, also when the agent opens a new checkpoint. A view of another checkpoint shows a tip at the bottom right of its border. Press Ctrl + G to go to the view of the active checkpoint.

The other views help you follow the agents and debug them. The timeline shows each event of a checkpoint, one column per agent. The agents view shows the same agents as a tree, one group per round. Press Tab in the Hub to open the timeline. Press Tab again to cycle through the timeline, the agents and the chat of the selected agent. All three keep the same agent selected, and Enter opens its chat. Ctrl + R steps the chat detail through slim, tools and full. Ctrl + F searches a chat and the context that the agent gets. Ctrl + L shows the log console.

When something goes wrong, press F12 on any screen to call the Dungeon Doctor. F12 locks the viewed checkpoint, the patient, and opens a debug branch of it. The Doctor reads the full record of the patient: each round, tool call, failure and undone round. It finds the cause, heals the campaign with its workers, and opens a new checkpoint to hand the game back. Its kickoff message fits the last failure of the patient. Type your own message to ask about something else. You can also pick the debug mode when you create a branch in the Hub.
