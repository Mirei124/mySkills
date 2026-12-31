// Included only by the isolated takeover probe build.
void register_test_methods()
{
    methods->register_method("computer-use/test-input-activity", [this] (wf::json_t request)
    {
        if (request["source"].as_string() == "physical")
        {
            record(source::physical);
        } else
        {
            record(classify(nullptr));
        }
        return wf::ipc::json_ok();
    });
}

void unregister_test_methods()
{
    methods->unregister_method("computer-use/test-input-activity");
}
