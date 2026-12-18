import { FlaskConical, Settings } from "lucide-react";
import { useApp } from "@/store/app";
import { Button } from "@/components/ui/button";

/** Amber banner shown while the sidecar serves simulated demo data. */
export function DemoBanner() {
  const sidecar = useApp((s) => s.sidecar);
  const page = useApp((s) => s.page);
  const navigate = useApp((s) => s.navigate);
  const demoModePref = useApp((s) => s.settings.demo_mode ?? "auto");
  if (!(sidecar.state === "ready" && sidecar.demo) || page === "settings") return null;

  return (
    <div className="flex items-center justify-between gap-3 border-b border-warn/25 bg-warn-soft px-5 py-2 text-xs text-warn" role="status">
      <div className="flex items-center gap-2">
        <FlaskConical className="size-3.5 shrink-0" />
        <span>
          <strong className="font-semibold">Chế độ dữ liệu DEMO</strong> — giá, chỉ số và tin tức đều được mô phỏng, không dùng để giao dịch.
          {demoModePref === "auto" ? " Thêm khoá nguồn dữ liệu để chuyển sang dữ liệu thật." : null}
        </span>
      </div>
      <Button variant="outline" size="sm" className="h-7 shrink-0 border-warn/40 text-warn hover:bg-warn/10" onClick={() => navigate("settings")}>
        <Settings className="size-3.5" /> Cấu hình nguồn dữ liệu
      </Button>
    </div>
  );
}
