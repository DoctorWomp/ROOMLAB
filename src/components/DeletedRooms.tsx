import { api } from "../lib/api";
import type { DeletedRoom } from "../lib/schemas";
import { postedAt } from "../lib/time";
import { confirmAction, Modal, roomIcon, useRun } from "./ui";

/** Rooms that were deleted: bring one back, or delete it for good. */
export default function DeletedRooms({ runId, rooms, onRestored, onClose }: { runId: string; rooms: DeletedRoom[]; onRestored: (id: string) => void; onClose: () => void }) {
  const run = useRun();
  const restore = async (r: DeletedRoom) => {
    if (await run(() => api.restoreRoom(runId, r.id).then(() => true), `${r.name} is back`)) onRestored(r.id);
  };
  const erase = async (r: DeletedRoom) => {
    if (await confirmAction(`Delete ${r.name} for good? Its messages, pictures and files are removed from RoomLab's database and can't be brought back.\n\nCopies in forks, exports and backups are not touched, and neither are notes the agents wrote for themselves.`, "Delete for good")) await run(() => api.eraseRoom(runId, r.id), `${r.name} is gone for good`);
  };
  return (
    <Modal title="Deleted rooms" onClose={onClose}>
      {!rooms.length && <div className="faint">There are no deleted rooms.</div>}
      {rooms.map((r) => (
        <div key={r.id} className="card row" role="group" aria-label={r.name}>
          <span>{roomIcon(r.kind)}</span>
          <span className="grow"><b>{r.name}</b><div className="small muted">deleted {postedAt(r.deleted_at)?.short}</div></span>
          <button className="btn sm" onClick={() => restore(r)}>Restore</button>
          <button className="btn sm danger" onClick={() => erase(r)}>Delete for good</button>
        </div>
      ))}
    </Modal>
  );
}
