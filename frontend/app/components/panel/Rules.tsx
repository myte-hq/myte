import { useState } from "react"
import { FiChevronRight } from "react-icons/fi"
import Panel from "~/components/container/Panel"

type HouseRules = {
  name: string
  instructions: string
}

const rules: HouseRules[] = [
  {
    name: "First strike",
    instructions: "Something something hit first"
  },
  {
    name: "Second strike",
    instructions: "Something something hit after"
  },
]

export default function Rules() {
    const [open, setOpen] = useState(true)

    return (
        <Panel
            title="House Rules"
            icon="/icons/rules.svg"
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
                    {rules.map((rule) => (
                        <div key={rule.name}>
                            <div className="ml-8">{rule.name}</div>
                            <div className="text-xs ml-16">
                                {rule.instructions ? (
                                    <p>
                                        {rule.instructions}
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