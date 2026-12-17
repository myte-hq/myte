import { useState } from "react"
import { FiAward, FiPlus, FiStar, FiChevronRight } from "react-icons/fi"
import Panel from "~/components/container/Panel"

type PartyMember = {
  username: string
  characterName: string
  avatar: string | null
  isLeader: boolean
}

const party: PartyMember[] = [
  {
    username: "CoolUser123",
    characterName: "Jedi Bente Bent",
    avatar: "/avatar-leader.png",
    isLeader: true,
  },
  {
    username: "EvenCoolerUser123",
    characterName: "Jedi Katja Kaj",
    avatar: null,
    isLeader: false,
  },
  {
    username: "JustHappyToBeHere",
    characterName: "Sith Anne",
    avatar: null,
    isLeader: false,
  },
  {
    username: "xXSlayerRogueXx",
    characterName: "Jedi Lotte",
    avatar: null,
    isLeader: false,
  },
]

export default function Party() {
  const [open, setOpen] = useState(true)
  return (
    <Panel
      title="Party"
      icon="/icons/party.svg"
            className="flex-none overflow-hidden rounded-2xl border-2 border-border-panel bg-transparent"
      action={
        <button
          type="button"
          onClick={() => setOpen((value) => !value)}
          aria-label={`${open ? "Collapse" : "Expand"} skills and abilities`}
          aria-expanded={open}
        >
          <FiChevronRight
            aria-hidden="true"
            size={24}
            className={`text-border-panel transition-transform duration-200 cursor-pointer ${open ? "rotate-90" : ""}`}
          />
        </button>
      }>
      <div
  className={`grid overflow-hidden transition-[grid-template-rows] duration-200 ease-in-out ${
    open ? "grid-rows-[1fr]" : "grid-rows-[0fr]"
  }`}
>
      <div className="min-h-0 overflow-hidden">
      {/* Divider */}
      <div className="flex items-center my-2">
        <div className="h-px flex-1 bg-current opacity-60" />

        <FiStar size={18} className="shrink-0" />

        <div className="h-px flex-1 bg-current opacity-60" />
      </div>

      <div className=" flex justify-end">
        <button
            type="button"
            aria-label="Add party member"
            className="
              flex h-6 w-6 items-center justify-center cursor-pointer
              rounded-md
              bg-primary/20
              transition-colors
              hover:bg-primary/30
            "
          >
            <FiPlus size={22} />
          </button>
      </div>

      {/* Party members */}
      <div className="flex flex-col gap-2">
        {party.map((member) => (
          <div key={member.username} className="flex min-w-0 items-end gap-2">
            {/* Avatar */}
            <div className="relative shrink-0">
              {member.avatar ? (
                <img
                  src={member.avatar}
                  alt={member.characterName}
                  className="
                    size-[clamp(2.75rem,4vw,4rem)]
                    rounded-full
                    object-cover
                  "
                />
              ) : (
                <div
                  className="
                    size-[clamp(2.75rem,4vw,4rem)]
                    rounded-full
                    bg-muted
                  "
                />
              )}

              {/* Party leader icon */}
              {member.isLeader && (
                <FiAward
                  size={24}
                  title="Party leader"
                  className="
                    absolute
                    -top-3
                    left-1/2
                    -translate-x-1/2
                  "
                />
              )}
            </div>

            {/* Member information */}
            <div className="min-w-0 flex-1">
              <p
                className="
                  mb-1
                  truncate
                  text-muted-foreground
                "
              >
                {member.username}
              </p>

              <div
                className="
                  flex
                  min-h-10
                  items-center
                  rounded-xl
                  border-2
                  border-border-secondary
                  px-2 sm:px-3
                "
              >
                <p className="truncate text-base sm:text-lg">{member.characterName}</p>
              </div>
            </div>
          </div>
        ))}
        </div>
        </div>
    </div>
    </Panel>
  )
}
