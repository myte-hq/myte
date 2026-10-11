import type { Dm } from "@myte/shared"

// Test messages extracted from a myte_tui session save file.
// Matches 1:1 real Message output format of the harness.

export default [
  {
    type: "user",
    content: [
      {
        type: "text",
        text: "hello, create a simple beserk campaign for testing. link tools dont exist yet; just create lore entries.",
      },
    ],
  },
  {
    type: "assistant",
    content: [
      {
        type: "reasoning",
        reasoning: {
          id: null,
          text: 'The user wants a simple Berserk-themed campaign for testing. They want me to create lore entries only - no location links needed. Let me set up the basic campaign directives and create some lore entries.\n\nBerserk is a dark fantasy manga/anime series with themes of:\n- Dark medieval fantasy\n- Demons/Apostles\n- A lone swordsman (Guts) with a massive sword\n- The Band of the Hawk\n- The Brand of Sacrifice\n- Griffith/Femto\n- The God Hand\n\nLet me create a simple but evocative Berserk-inspired campaign. I\'ll set the directives and create some core lore entries.\n\nI need to use the Worldsmith worker to create these. Let me think about what to create:\n\n1. Campaign directives: Dark fantasy, Berserk-inspired\n2. Characters: A Guts-like protagonist, a Griffith-like antagonist, maybe a couple more\n3. Locations: A few key locations\n4. Items: A massive sword, maybe the Brand\n5. Regions: A dark fantasy region\n\nSince the user said "simple" and "for testing," I\'ll keep it lean but flavorful. Let me prompt the Worldsmith to create everything. But I should be careful about race conditions if I make parallel calls - I\'ll give each worker non-overlapping tasks.\n\nActually, I can make one comprehensive call to Worldsmith asking it to create all the entries. Or I could split into a few parallel calls touching different categories (characters, locations, items, regions, directives). Since they touch different entries, parallel should be fine.\n\nLet me do that - parallel calls for different lore categories.',
        },
      },
      {
        type: "text",
        text: "Right then! A dark fantasy *Berserk*-inspired campaign, nice and lean for testing. Let me forge the bones of this world — directives, a few characters, locations, items, and regions — all at once since they don't overlap.",
      },
      {
        type: "tool_call",
        tool_call: {
          id: "",
          internal_call_id: "call-1",
          function: {
            name: "Worldsmith",
            arguments: {
              prompt:
                'Set the campaign directives with these values:\n- title: "The Brand and the Blade"\n- genre: "Dark Fantasy"\n- premise: "In a world scarred by the Godhand\'s ascension, a lone branded warrior wanders the frontier between the living and the damned, hunted by apostles and haunted by a betrayal that shattered his brotherhood. He carries a sword too large for any man and a brand that bleeds when demons draw near."\n- voice: "Grim, visceral, and melancholic — narration favors terse prose, blood-soaked imagery, and fleeting moments of warmth in a world gone dark."',
            },
          },
        },
      },
      {
        type: "tool_call",
        tool_call: {
          id: "",
          internal_call_id: "call-2",
          function: {
            name: "Worldsmith",
            arguments: {
              prompt:
                'Create a character lore entry named "Garn the Black" with this description: A towering, scarred warrior wielding a slab of iron masquerading as a sword. Once the raid captain of the Iron Hawks, he was branded by the Godhand during the Eclipse — a ritual sacrifice that devoured his comrades. Now he wanders the frontier, a walking magnet for apostles and restless spirits. His left eye is gone, sealed shut by a pale scar. He speaks rarely and trusts no one. His only companion is a small elf-like spirit named Puck that follows him for reasons unknown.\nSet his archetype to "Branded Swordsman" and note he is the player character.',
            },
          },
        },
      },
      {
        type: "tool_call",
        tool_call: {
          id: "",
          internal_call_id: "call-3",
          function: {
            name: "Worldsmith",
            arguments: {
              prompt:
                'Create a character lore entry named "Lord Falk" with this description: Once the charismatic founder and leader of the Iron Hawks, a mercenary company that carved a kingdom from blood and ambition. Betrayed his closest companions during the Eclipse to ascend as the fifth member of the Godhand, a being of terrifying beauty and absolute cruelty. Now he rules the rebuilt capital of Midrun from a throne of pale bone, his human face a mask over something vast and hungry. He still wears the face of a friend.\nSet his archetype to "Ascended Godhand / Antagonist".',
            },
          },
        },
      },
      {
        type: "tool_call",
        tool_call: {
          id: "",
          internal_call_id: "call-4",
          function: {
            name: "Worldsmith",
            arguments: {
              prompt:
                'Create a character lore entry named "Moss" with this description: A young woman from the frontier village of Thornfield, orphaned when apostles burned her home. She survived by hiding in a root cellar and emerged to find everyone she knew turned to ash. Quick with a sling and quicker with her tongue, she attaches herself to Garn the Black despite his objections. She carries a leather-bound journal that belonged to her father — a former scribe — and believes someone must record what the world has become.\nSet her archetype to "Survivor / Potential Companion".',
            },
          },
        },
      },
      {
        type: "tool_call",
        tool_call: {
          id: "",
          internal_call_id: "call-5",
          function: {
            name: "Worldsmith",
            arguments: {
              prompt:
                'Create a region lore entry named "The Ashen Frontier" with this description: The eastern marches of the old kingdom, now a lawless belt of burned villages, corrupted forests, and wandering apostle bands. The soil here turns black and bitter in autumn, and travelers report hearing voices in the wind that speak in a language no one remembers. Few kingdoms claim it; fewer dare to patrol it. It is the perfect place for a branded man to hide — or to be found.',
            },
          },
        },
      },
      {
        type: "tool_call",
        tool_call: {
          id: "",
          internal_call_id: "call-6",
          function: {
            name: "Worldsmith",
            arguments: {
              prompt:
                'Create a location lore entry named "Thornfield" with this description: A burned-out village on the edge of the Ashen Frontier. Charred timber frames stand like ribcages against a perpetually grey sky. A single stone well still stands at the center of the ruins, its water reported to be clean. The village was the site of a minor apostle feeding frenzy three years ago. Moss is the only known survivor. The surrounding fields are overgrown with a black-leafed weed that local folklore says feeds on grief.',
            },
          },
        },
      },
      {
        type: "tool_call",
        tool_call: {
          id: "",
          internal_call_id: "call-7",
          function: {
            name: "Worldsmith",
            arguments: {
              prompt:
                'Create a location lore entry named "The Iron Keep of Midrun" with this description: The seat of power in the rebuilt capital, where Lord Falk holds court. The keep was reconstructed from pale stone said to be mined from a quarry of fossilized bone. Its halls echo with the sound of distant choirs — though no singers can be found. The inner sanctum is forbidden to all living things except Falk himself. The gates are always open. No one who enters unwelcomed leaves.',
            },
          },
        },
      },
      {
        type: "tool_call",
        tool_call: {
          id: "",
          internal_call_id: "call-8",
          function: {
            name: "Worldsmith",
            arguments: {
              prompt:
                'Create an item lore entry named "The Slab" with this description: Garn\'s weapon — a sword of impossible size, roughly five feet of crude iron with no decoration, no guard, and a grip wrapped in old leather. It was forged by a mad smith in a frontier town that no longer exists, said to have quenched the blade in apostle blood. It is too heavy for most humans to lift, let alone swing. It dents armor, shatters lesser blades, and makes no sound when drawn — only a faint hum when apostles are near.',
            },
          },
        },
      },
      {
        type: "tool_call",
        tool_call: {
          id: "",
          internal_call_id: "call-9",
          function: {
            name: "Worldsmith",
            arguments: {
              prompt:
                'Create an item lore entry named "The Brand of Sacrifice" with this description: A mark burned into the back of Garn\'s neck — two crescent moons and a row of teeth, like a mouth closing. It was placed upon him during the Eclipse by the Godhand as a beacon: it bleeds when apostles or spirits of the dead are near, and the closer or more powerful the entity, the more violently it bleeds. It cannot be removed by any known means. Some nights it burns so fiercely that Garn cannot sleep.',
            },
          },
        },
      },
    ],
  },
  {
    type: "user",
    content: [
      {
        type: "tool_result",
        result: {
          id: "",
          name: "Worldsmith",
          internal_call_id: "call-1",
          is_error: false,
          content: [
            {
              type: "text",
              text: 'All four campaign directives have been set successfully: the title is now "The Brand and the Blade," the genre is "Dark Fantasy," the premise establishes a lone branded warrior hunted across a scarred world, and the voice directive calls for grim, visceral, melancholic narration with terse prose and blood-soaked imagery.',
            },
          ],
        },
      },
      {
        type: "tool_result",
        result: {
          id: "",
          name: "Worldsmith",
          internal_call_id: "call-2",
          is_error: false,
          content: [
            {
              type: "text",
              text: 'Character **Garn the Black** (id: `dBQtNw`) has been created. The description was split across the three fields: physical traits and archetype tag in the description, his Iron Hawks backstory and the Eclipse branding in the background, and his distrustful nature alongside the Puck companion detail in personality. The alts include "Garn," "the Black," and "Branded Swordsman" for lore-query flexibility.',
            },
          ],
        },
      },
      {
        type: "tool_result",
        result: {
          id: "",
          name: "Worldsmith",
          internal_call_id: "call-3",
          is_error: false,
          content: [
            {
              type: "text",
              text: 'Created the character **Lord Falk** (ID: `Zrp-Uw`) with the archetype "Ascended Godhand / Antagonist" embedded in his description. His background covers the Iron Hawks founding, the Eclipse betrayal, and his ascension as the fifth Godhand. His personality reflects his charismatic-yet-hungry duality, with the haunting detail that the stolen face he wears belonged to someone he once loved.',
            },
          ],
        },
      },
      {
        type: "tool_result",
        result: {
          id: "",
          name: "Worldsmith",
          internal_call_id: "call-4",
          is_error: false,
          content: [
            {
              type: "text",
              text: "Character **Moss** has been created successfully. She's defined as a survivor from the burned village of Thornfield, carrying her father's scribe's journal, with a sharp tongue and sling skills, attached to Garn the Black. Her archetype (\"Survivor / Potential Companion\") is included in the description field, and her backstory, personality, and journal are split across the appropriate fields.",
            },
          ],
        },
      },
      {
        type: "tool_result",
        result: {
          id: "",
          name: "Worldsmith",
          internal_call_id: "call-5",
          is_error: false,
          content: [
            {
              type: "text",
              text: 'Region **"The Ashen Frontier"** has been created with the provided description. Alternate names (for lore querying) include "Ashen Frontier," "the Frontier," and "the Ashen Marches."',
            },
          ],
        },
      },
      {
        type: "tool_result",
        result: {
          id: "",
          name: "Worldsmith",
          internal_call_id: "call-6",
          is_error: false,
          content: [
            {
              type: "text",
              text: 'Created the location **Thornfield** with the provided description. Alt names "the burned village" and "the ruins of Thornfield" were added for lore querying. No other details were invented beyond what was given.',
            },
          ],
        },
      },
      {
        type: "tool_result",
        result: {
          id: "",
          name: "Worldsmith",
          internal_call_id: "call-7",
          is_error: false,
          content: [
            {
              type: "text",
              text: 'Location created successfully. "The Iron Keep of Midrun" (ID: WKKAqb) now exists in the campaign lorebook with the provided description and the alternate names "Iron Keep," "Midrun Keep," and "the Keep" for lore querying.',
            },
          ],
        },
      },
      {
        type: "tool_result",
        result: {
          id: "",
          name: "Worldsmith",
          internal_call_id: "call-8",
          is_error: false,
          content: [
            {
              type: "text",
              text: 'Created the item **The Slab** with the full description provided. It\'s tracked under alternate names "Slab," "Garn\'s sword," and "Garn\'s weapon" for lore querying.',
            },
          ],
        },
      },
      {
        type: "tool_result",
        result: {
          id: "",
          name: "Worldsmith",
          internal_call_id: "call-9",
          is_error: false,
          content: [
            {
              type: "text",
              text: 'Created the item **"The Brand of Sacrifice"** with the full description provided. It is tracked under alternate names "Brand," "the Brand," "Garn\'s brand," and "the mark" for lore querying purposes.',
            },
          ],
        },
      },
    ],
  },
  {
    type: "assistant",
    content: [
      {
        type: "reasoning",
        reasoning: {
          id: null,
          text: "All entries created successfully. Let me summarize what was built.",
        },
      },
      {
        type: "text",
        text: "Done! Here's what the forge produced — a lean, grimdark testing campaign:\n\n---\n\n### ⚔️ The Brand and the Blade\n**Genre:** Dark Fantasy\n**Premise:** A lone branded swordsman wanders a frontier between the living and the damned, hunted by apostles and haunted by betrayal.\n\n---\n\n**Characters**\n| Name | Archetype | Summary |\n|---|---|---|\n| **Garn the Black** | Branded Swordsman (PC) | One-eyed loner hauling an absurd slab of iron. Sole survivor of the Eclipse. Trusts no one — except maybe the little spirit that won't leave him alone. |\n| **Lord Falk** | Ascended Godhand / Antagonist | Once Garn's brother-in-arms, now a god wearing a stolen face. Rules from a bone-throne. | \n| **Moss** | Survivor / Potential Companion | Last living soul of Thornfield. Quick tongue, quicker sling. Insists on following Garn. |\n\n**Region**\n- **The Ashen Frontier** — Lawless eastern marches. Black soil, corrupted woods, and voices in the wind.\n\n**Locations**\n- **Thornfield** — Burned village ruins. A single clean well remains. Moss's origin.\n- **The Iron Keep of Midrun** — Falk's seat. Pale bone-stone halls that sing with no singers.\n\n**Items**\n- **The Slab** — Five feet of crude iron quenched in apostle blood. Too heavy for mortals. Hums when demons are near.\n- **The Brand of Sacrifice** — The mark on Garn's neck. It bleeds when evil approaches. It cannot be removed.\n\n---\n\nEverything is in the lorebook and ready for play. No location links yet, as you asked. Want me to flesh anything out further, or are we good to test? [markdown link test](https://google.com)",
      },
    ],
  },
] satisfies Dm.Message[]
