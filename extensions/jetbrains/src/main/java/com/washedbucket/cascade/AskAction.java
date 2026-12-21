// Source file `extensions/jetbrains/src/main/java/com/washedbucket/cascade/AskAction.java`.

package com.washedbucket.cascade;

import com.google.gson.Gson;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import com.intellij.credentialStore.CredentialAttributes;
import com.intellij.ide.passwordSafe.PasswordSafe;
import com.intellij.openapi.actionSystem.AnAction;
import com.intellij.openapi.actionSystem.AnActionEvent;
import com.intellij.openapi.actionSystem.CommonDataKeys;
import com.intellij.openapi.editor.Editor;
import com.intellij.openapi.fileEditor.FileEditorManager;
import com.intellij.openapi.progress.ProgressIndicator;
import com.intellij.openapi.progress.ProgressManager;
import com.intellij.openapi.progress.Task;
import com.intellij.openapi.project.Project;
import com.intellij.openapi.ui.Messages;
import com.intellij.testFramework.LightVirtualFile;
import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.time.Duration;
import java.util.List;
import java.util.Map;
import org.jetbrains.annotations.NotNull;

public final class AskAction extends AnAction {
    private static final CredentialAttributes KEY = new CredentialAttributes("Cascade API key");

    @Override
    public void actionPerformed(@NotNull AnActionEvent event) {
        Project project = event.getProject();
        if (project == null) return;
        Editor editor = event.getData(CommonDataKeys.EDITOR);
        String selection = editor == null ? null : editor.getSelectionModel().getSelectedText();
        String question = Messages.showInputDialog(project, selection == null ? "Question" : "Question about the selection", "Ask Cascade", null);
        if (question == null || question.isBlank()) return;
        String stored = PasswordSafe.getInstance().getPassword(KEY);
        if (stored == null || stored.isBlank()) {
            stored = Messages.showPasswordDialog(project, "Cascade API key", "Ask Cascade", null);
            if (stored == null || stored.isBlank()) return;
            PasswordSafe.getInstance().setPassword(KEY, stored);
        }
        String key = stored;
        String prompt = selection == null ? question : question + "\n\n```\n" + selection + "\n```";
        ProgressManager.getInstance().run(new Task.Backgroundable(project, "Cascade is answering", true) {
            private String answer;

            @Override
            public void run(@NotNull ProgressIndicator indicator) {
                try {
                    answer = ask(key, prompt);
                } catch (Exception e) {
                    throw new RuntimeException("Cascade: " + e.getMessage(), e);
                }
            }

            @Override
            public void onSuccess() {
                FileEditorManager.getInstance(project).openFile(new LightVirtualFile("cascade.md", answer), true);
            }

            @Override
            public void onThrowable(@NotNull Throwable error) {
                // A refused key is forgotten, so the next question asks for a new one.
                if (String.valueOf(error.getMessage()).contains("key")) PasswordSafe.getInstance().setPassword(KEY, null);
                Messages.showErrorDialog(project, error.getMessage(), "Ask Cascade");
            }
        });
    }

    private static String ask(String key, String prompt) throws Exception {
        String port = System.getenv().getOrDefault("CASCADE_PORT", "8686");
        String model = System.getenv().getOrDefault("CASCADE_MODEL", "default");
        String body = new Gson().toJson(Map.of("model", model, "messages", List.of(Map.of("role", "user", "content", prompt))));
        HttpRequest request = HttpRequest.newBuilder(URI.create("http://127.0.0.1:" + Integer.parseInt(port) + "/v1/chat/completions"))
                .timeout(Duration.ofMinutes(10))
                .header("authorization", "Bearer " + key)
                .header("content-type", "application/json")
                .POST(HttpRequest.BodyPublishers.ofString(body))
                .build();
        HttpClient client = HttpClient.newBuilder().version(HttpClient.Version.HTTP_1_1).build();
        HttpResponse<String> response = client.send(request, HttpResponse.BodyHandlers.ofString());
        JsonObject reply = JsonParser.parseString(response.body()).getAsJsonObject();
        if (response.statusCode() != 200) {
            throw new IllegalStateException(reply.getAsJsonObject("error").get("message").getAsString());
        }
        return reply.getAsJsonArray("choices").get(0).getAsJsonObject().getAsJsonObject("message").get("content").getAsString();
    }
}
