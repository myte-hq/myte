import { useState } from "react"
import { FiChevronRight } from "react-icons/fi"
import { P } from "ts-pattern"
import Panel from "~/components/container/Panel"

type ItemsCodex = {
  name: string
  use_cases?: string
  visual?: string
  physical?: string
}

const items: ItemsCodex[] = [
  {
    name: "Sword",
  },
  {
    name: "Lightsaber",
    visual: "Lorem ipsum dolor sit amet, consectetur adipiscing elit. Fusce non luctus sem. Nullam egestas semper sem id porta. Nulla condimentum.", 
  },
  {
    name: "Hood"
  },
  {
    name: "Kyber Crystal Fragments",
    visual: "If a kyber crystal cracks or breaks, it becomes extremely unstable.",
  },
]
export default function Codex() {
    const [open, setOpen] = useState(true)

    return (
        <Panel
            title="Items Codex"
            icon="/icons/codex.svg"
            className="flex-none overflow-hidden rounded-2xl border-2 border-border-panel bg-transparent"
            attribute={
                <p className="bg-[#d9f0d6] text-[#314534] min-w-12 rounded-xl px-3 py-1 text-center text-sm">{items.length}</p>
            }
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
                    {items.map((item) => (
                        <div key={item.name}>
                            <div className="ml-8">{item.name}</div>
                            <div className="text-xs ml-16">
                                {item.visual ? (
                                    <p>
                                        {item.visual}
                                    </p>
                                ) : null}
                                {item.use_cases ? (
                                    <p>
                                    {item.use_cases}
                                    </p>
                                ) : null}
                                {item.physical ? (
                                    <p>
                                        {item.physical}
                                    </p>
                                ) : null}
                            </div>
                        </div>
                    )
                    )}
                </div>
            </div>
        </Panel>

    )
}