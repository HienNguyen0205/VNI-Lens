import React from "react";
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { Toaster } from "sonner";
import App from "./App";
import { ApiErr } from "@/lib/api";
import { useApp } from "@/store/app";
import { TooltipProvider } from "@/components/ui/tooltip";
import "react-grid-layout/css/styles.css";
import "react-resizable/css/styles.css";
import "./index.css";

const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      refetchOnWindowFocus: false,
      retry: (failureCount, error) => ApiErr.from(error).retryable && failureCount < 2,
      retryDelay: (attempt) => Math.min(1000 * 2 ** attempt, 5000),
    },
  },
});

function ThemedToaster() {
  const theme = useApp((s) => s.theme);
  return <Toaster theme={theme} position="bottom-right" closeButton richColors toastOptions={{ style: { fontFamily: "inherit" } }} />;
}

createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <QueryClientProvider client={queryClient}>
      <TooltipProvider delayDuration={250}>
        <App />
        <ThemedToaster />
      </TooltipProvider>
    </QueryClientProvider>
  </React.StrictMode>,
);
