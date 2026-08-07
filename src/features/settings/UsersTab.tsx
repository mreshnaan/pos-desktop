import { useEffect, useState } from "react";
import { toast } from "sonner";
import { usersRepo } from "@/data/repositories/users";
import type { UserDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { useAuth } from "@/auth/AuthProvider";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { UserFormDialog } from "./UserFormDialog";

export function UsersTab() {
  const { uid } = useAuth();
  const [users, setUsers] = useState<WithId<UserDoc>[]>([]);
  const [formOpen, setFormOpen] = useState(false);

  useEffect(() => usersRepo.watchAll(setUsers), []);

  async function toggleActive(row: WithId<UserDoc>) {
    const { id, ...rest } = row;
    try {
      await usersRepo.save(id, { ...rest, active: !rest.active });
      toast.success(rest.active ? "User deactivated" : "User activated");
    } catch {
      toast.error("Failed to update user");
    }
  }

  return (
    <div className="space-y-3">
      <div className="flex items-center justify-end">
        <Button onClick={() => setFormOpen(true)}>New user</Button>
      </div>
      <table className="w-full text-sm">
        <thead>
          <tr className="border-b text-left text-muted-foreground">
            <th className="py-1.5 font-medium">Name</th>
            <th className="py-1.5 font-medium">Role</th>
            <th className="py-1.5 font-medium">Status</th>
            <th className="py-1.5 font-medium" />
          </tr>
        </thead>
        <tbody>
          {users.map((u) => (
            <tr key={u.id} className="border-b">
              <td className="py-1.5">{u.name}</td>
              <td className="py-1.5 capitalize">{u.role}</td>
              <td className="py-1.5">
                <Badge variant={u.active ? "default" : "secondary"}>
                  {u.active ? "Active" : "Inactive"}
                </Badge>
              </td>
              <td className="py-1.5 text-right">
                {/* An admin can't deactivate their own account — otherwise they'd lock
                    themselves out immediately (AuthProvider signs out inactive users). */}
                {u.id !== uid && (
                  <Button variant="outline" size="sm" onClick={() => void toggleActive(u)}>
                    {u.active ? "Deactivate" : "Activate"}
                  </Button>
                )}
              </td>
            </tr>
          ))}
          {users.length === 0 && (
            <tr>
              <td className="py-4 text-muted-foreground" colSpan={4}>
                No users yet
              </td>
            </tr>
          )}
        </tbody>
      </table>
      <UserFormDialog open={formOpen} onClose={() => setFormOpen(false)} />
    </div>
  );
}
