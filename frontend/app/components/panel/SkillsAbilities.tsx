import { useState } from "react"
import { FiChevronRight } from "react-icons/fi"
import Panel from "~/components/container/Panel"

const skills = [
  { name: "Force Control", modifier: 4 },
  { name: "Lightsaber skill", modifier: 7 },
  { name: "Engineering", modifier: 1 },
  { name: "Diplomacy", modifier: 2 },
  { name: "Intimidation", modifier: -2 },
  { name: "Agility", modifier: 3 },
]

export default function SkillsAbilities() {
  const [open, setOpen] = useState(true)

  return (
    <Panel
      title="Skills and Abilities"
      icon="/icons/skills.png"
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
      }
    >
      <div
        className={`grid transition-[grid-template-rows] duration-200 ease-in-out ${
          open ? "grid-rows-[1fr]" : "grid-rows-[0fr]"
        }`}
      >
        <div className="min-h-0 overflow-hidden">
          <div className="flex flex-col gap-2">
            {skills.map((skill) => {
              const isPositive = skill.modifier >= 0

              return (
                <div key={skill.name} className="flex min-w-0 items-center justify-between gap-3">
                  <p className="min-w-0 wrap-break-word text-muted-foreground">{skill.name}</p>

                  <span
                    className={`min-w-12 rounded-xl px-3 py-1 text-center text-sm ${
                      isPositive ? "bg-[#d9f0d6] text-[#314534]" : "bg-[#f1d7d7] text-[#5d3a3a]"
                    }`}
                  >
                    {skill.modifier > 0 ? "+" : ""}
                    {skill.modifier}
                  </span>
                </div>
              )
            })}
          </div>
        </div>
      </div>
    </Panel>
  )
}
