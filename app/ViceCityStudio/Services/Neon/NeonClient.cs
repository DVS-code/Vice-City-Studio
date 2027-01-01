using System.Net.Http;
using System.Net.Http.Headers;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace GTA6TechStudio.Services.Neon;

/// <param name="Fallback">whether the API can answer with another model when this one declines</param>
/// <param name="In">dollars for a million tokens, as are the other prices</param>
public sealed record NeonModel(string Id, string Name, double In, double Out, double Read, bool Fallback)
{
    public override string ToString() => Name;

    public static readonly NeonModel[] All =
    {
        new("claude-opus-5-6", "Opus 5.6: best", 4, 20, 0.20, true),
        new("claude-sonnet-5-6", "Sonnet 5.6: half the price", 2, 10, 0.10, true),
        new("claude-haiku-5-5", "Haiku 5.5: cheapest", 0.10, 0.50, 0.01, false)
    };

    public static NeonModel Of(string? id) => All.FirstOrDefault(m => m.Id == id) ?? All[0];
}

/// <summary>What went wrong with a request, in words for the user.</summary>
public sealed class NeonException(string message, bool key = false) : Exception(message)
{
    /// <summary>Whether the key is what is wrong.</summary>
    public bool Key { get; } = key;
}

/// <summary>Claude's Messages API over HTTP: one request, its answer read as it is written.</summary>
public static class NeonClient
{
    private static readonly HttpClient Http = new() { Timeout = Timeout.InfiniteTimeSpan };

    private static string Url =>
#if DEBUG
        Environment.GetEnvironmentVariable("VCS_NEON_URL") is { Length: > 0 } test ? test :
#endif
        "https://api.anthropic.com/v1/messages";

    /// <summary>Sends a request and gives the finished message. Busy servers are asked again.</summary>
    /// <param name="text">gets the answer's text as it comes; true for a note between steps</param>
    /// <param name="again">called when what came so far is void, as the request is sent anew</param>
    public static async Task<JsonObject> SendAsync(string key, JsonObject body, string betas, Action<bool, string> text, Action again, CancellationToken stop)
    {
        for (int tried = 0; ; tried++)
        {
            try { return await OnceAsync(key, body, betas, text, stop); }
            catch (BusyException ex) when (tried < 4)
            {
                App.Log($"neon: {ex.Message}, trying again");
                again();
                await Task.Delay(ex.Wait ?? TimeSpan.FromSeconds(2 << tried), stop);
            }
            catch (BusyException ex) { throw new NeonException(ex.Message); }
            catch (Exception ex) when (ex is HttpRequestException or IOException && !stop.IsCancellationRequested)
            {
                if (tried >= 2) throw new NeonException("Claude can't be reached. Is this PC online?");
                again();
                await Task.Delay(2000, stop);
            }
        }
    }

    private sealed class BusyException(string message, TimeSpan? wait) : Exception(message)
    {
        public TimeSpan? Wait { get; } = wait;
    }

    private static async Task<JsonObject> OnceAsync(string key, JsonObject body, string betas, Action<bool, string> text, CancellationToken stop)
    {
        // a line comes at least every few seconds while Claude works; silence means the line is dead
        using var quiet = CancellationTokenSource.CreateLinkedTokenSource(stop);
        var patience = TimeSpan.FromMinutes(3);
        quiet.CancelAfter(patience);
        try
        {
            using var ask = new HttpRequestMessage(HttpMethod.Post, Url) { Content = new StringContent(await Task.Run(() => body.ToJsonString()), Encoding.UTF8, "application/json") };
            ask.Headers.Add("x-api-key", key);
            ask.Headers.Add("anthropic-version", "2026-10-21");
            ask.Headers.Add("anthropic-beta", betas);
            using var answer = await Http.SendAsync(ask, HttpCompletionOption.ResponseHeadersRead, quiet.Token);
            if (!answer.IsSuccessStatusCode) throw Wrong((int)answer.StatusCode, await answer.Content.ReadAsStringAsync(quiet.Token), answer.Headers.RetryAfter);
            using var reader = new StreamReader(await answer.Content.ReadAsStreamAsync(quiet.Token), Encoding.UTF8);
            return await ReadAsync(reader, text, () => quiet.CancelAfter(patience), quiet.Token);
        }
        catch (OperationCanceledException) when (!stop.IsCancellationRequested) { throw new BusyException("Claude stopped answering.", null); }
    }

    private static Exception Wrong(int status, string answer, RetryConditionHeaderValue? retry)
    {
        string? type = null, said = null;
        try
        {
            var error = JsonNode.Parse(answer)?["error"];
            (type, said) = ((string?)error?["type"], (string?)error?["message"]);
        }
        catch (Exception ex) when (ex is JsonException or InvalidOperationException) { }
        App.Log($"neon: {status} {type} {said}");
        return status switch
        {
            401 => new NeonException("The API key isn't valid.", key: true),
            403 => new NeonException("The API key may not do this.", key: true),
            404 => new NeonException("The API key has no access to this model. Start a chat with another one."),
            413 => new NeonException("This chat has become too long. Start a new one."),
            429 or >= 500 => new BusyException(status == 429 ? "The API key's limit is reached for now." : "Claude is busy.", retry?.Delta is { } d && d < TimeSpan.FromMinutes(1) ? d : null),
            _ when said?.Contains("credit balance", StringComparison.OrdinalIgnoreCase) == true => new NeonException("The API key's account has no credit left."),
            _ => new NeonException(said ?? $"Claude answered {status}.")
        };
    }

    /// <summary>Puts the message together from the events of the stream (server-sent events).</summary>
    internal static async Task<JsonObject> ReadAsync(TextReader reader, Action<bool, string> text, Action alive, CancellationToken stop)
    {
        JsonObject? message = null;
        var blocks = new SortedDictionary<int, JsonObject>();
        var inputs = new Dictionary<int, StringBuilder>();
        var texts = new Dictionary<(int, string), StringBuilder>();
        bool done = false;
        while (!done && await reader.ReadLineAsync(stop) is { } line)
        {
            alive();
            if (!line.StartsWith("data:", StringComparison.Ordinal)) continue;
            if (JsonNode.Parse(line[5..]) is not JsonObject e) continue;
            switch ((string?)e["type"])
            {
                case "message_start": message = (JsonObject)e["message"]!.DeepClone(); break;
                case "content_block_start":
                    blocks[(int)e["index"]!] = (JsonObject)e["content_block"]!.DeepClone();
                    if ((string?)e["content_block"]!["text"] is { Length: > 0 } first) text(false, first);
                    break;
                case "content_block_delta":
                {
                    int i = (int)e["index"]!;
                    var d = (JsonObject)e["delta"]!;
                    void Add(string field, string more)
                    {
                        if (!texts.TryGetValue((i, field), out var all)) texts[(i, field)] = all = new StringBuilder((string?)blocks[i][field] ?? "");
                        all.Append(more);
                    }
                    switch ((string?)d["type"])
                    {
                        case "text_delta": Add("text", (string)d["text"]!); text(false, (string)d["text"]!); break;
                        case "thinking_delta":
                            Add("thinking", (string?)d["thinking"] ?? "");
                            if ((string?)d["thinking"] is { Length: > 0 } note) text(true, note);
                            break;
                        case "signature_delta": Add("signature", (string?)d["signature"] ?? ""); break;
                        case "input_json_delta":
                            if (!inputs.TryGetValue(i, out var json)) inputs[i] = json = new StringBuilder();
                            json.Append((string?)d["partial_json"]);
                            break;
                        case "citations_delta":
                            if (blocks[i]["citations"] is not JsonArray all) blocks[i]["citations"] = all = new JsonArray();
                            all.Add(d["citation"]!.DeepClone());
                            break;
                        case "compaction_delta":
                            foreach (var (field, value) in d.Where(f => f.Key != "type").ToList()) blocks[i][field] = value?.DeepClone();
                            break;
                    }
                    break;
                }
                case "message_delta":
                    foreach (var (field, value) in (JsonObject)e["delta"]!) message![field] = value?.DeepClone();
                    if (e["usage"] is JsonObject usage)
                    {
                        if (message!["usage"] is not JsonObject whole) message["usage"] = whole = new JsonObject();
                        foreach (var (field, value) in usage) whole[field] = value?.DeepClone();
                    }
                    break;
                case "message_stop": done = true; break;
                case "error":
                    throw (string?)e["error"]?["type"] is "overloaded_error" or "api_error" or "rate_limit_error"
                        ? new BusyException("Claude is busy.", null) : new NeonException((string?)e["error"]?["message"] ?? "Claude broke off.");
            }
        }
        if (message == null || !done) throw new IOException("the answer broke off");
        foreach (var ((i, field), all) in texts) blocks[i][field] = all.ToString();
        foreach (var (i, json) in inputs)
        {
            // the API leaves checking it to us (eager_input_streaming)
            try { blocks[i]["input"] = JsonNode.Parse(json.Length == 0 ? "{}" : json.ToString()) as JsonObject ?? throw new JsonException(); }
            catch (JsonException) { blocks[i]["input"] = new JsonObject { ["INVALID_JSON"] = json.ToString() }; }
        }
        message["content"] = new JsonArray(blocks.Values.ToArray<JsonNode?>());
        return message;
    }

    /// <summary>What a message cost, in dollars, about: its usage at the model's prices.</summary>
    public static double Cost(NeonModel model, JsonObject? usage)
    {
        if (usage == null) return 0;
        double Of(JsonNode u)
        {
            double N(string field) => u[field] is JsonValue v && v.TryGetValue(out double n) ? n : 0;
            double more = model.Id.Contains("haiku") && N("input_tokens") + N("cache_read_input_tokens") + N("cache_creation_input_tokens") > 100_000 ? 5 : 1;
            return more * (N("input_tokens") * model.In + N("cache_creation_input_tokens") * model.In * 1.25 + N("cache_read_input_tokens") * model.Read + N("output_tokens") * model.Out) / 1e6;
        }
        // with more than one pass (a summary of the chat, another model), the total leaves some out
        var sum = usage["iterations"] is JsonArray { Count: > 0 } passes ? passes.Sum(p => Of(p!)) : Of(usage);
        return sum + ((double?)usage["server_tool_use"]?["web_search_requests"] ?? 0) * 0.01;
    }
}
