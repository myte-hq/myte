import { FiStar } from "react-icons/fi"
import type { StreamStatus } from "~/state/promptStream"

type DungeonMasterProps = {
  avatar?: string | null
  status?: string
  activeWorkerCount?: number
}

export default function DungeonMaster({
  avatar = "/images/dungeon-master.png",
  status,
  activeWorkerCount
}: DungeonMasterProps) {
  return (
    <div className="flex-none">
      <div className="flex flex-col">
        <h2 className="font-serif text-2xl text-center">Dungeon Master</h2>
        <div className="flex justify-center">
          <div className="h-25 w-25 overflow-hidden rounded-full bg-muted-foreground">
            {avatar ? (
              <img src={avatar} alt="Dungeon Master" className="h-full w-full object-cover" />
            ) : (
              <div className="h-full w-full bg-muted" />
            )}
          </div>
        </div>

        <p className="text-center font-serif text-lg">
          {status ?? "Your storytelling Assistant"}
          {(activeWorkerCount && activeWorkerCount > 0) ? (
            <span className="text-muted">&nbsp;{activeWorkerCount} worker(s) running</span>
          ) : null}
        </p>

      </div>
    </div>
  )
}
